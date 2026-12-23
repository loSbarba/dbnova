use super::*;

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, title: String, screenshot: Option<PathBuf>, demo: Option<String>, lang: Option<crate::i18n::Lang>, files: Vec<PathBuf>, instance: Option<crate::instance::Instance>) -> Self {
        // which graphics backend and card the window actually got (helps with driver problems)
        let gfx = match &cc.wgpu_render_state {
            Some(rs) => {
                let i = rs.adapter.get_info();
                crate::applog::write(&format!("Grafica: wgpu {:?} · {} · driver {} {}", i.backend, i.name, i.driver, i.driver_info));
                Some(crate::diagnostics::Gfx { backend: format!("{:?}", i.backend), name: i.name.clone(), driver: i.driver.clone(), driver_info: i.driver_info.clone() })
            }
            None => {
                crate::applog::write("Grafica: wgpu non disponibile");
                None
            }
        };
        let mut store = Store::load().unwrap_or_default();
        crate::i18n::set(lang.unwrap_or_else(|| crate::i18n::of_setting_here(&store.language)));
        // screenshot and demo runs only look: nothing is written in the data folder
        let look_only = model::look_only();
        store.no_save = look_only;
        // their sample database is a copy in the temporary folder (`sample::sample_path`)
        if look_only {
            let copy = crate::sample::ensure_sample().ok().map(|p| p.to_string_lossy().to_string());
            for c in store.connections.iter_mut().filter(|c| c.sample) {
                c.file_path = copy.clone().unwrap_or_default();
            }
        }
        // passwords saved in clear by earlier versions move to the system's password store
        if !store.no_save {
            let (moved, failed, changed) = store.migrate_passwords(|id, pw| crate::secrets::set(id, pw).map_err(|e| e.to_string()));
            if moved > 0 {
                crate::applog::write(&format!("Password: {moved} spostate da connections.json in {}", crate::secrets::backend_label()));
            }
            for f in &failed {
                crate::applog::write(&format!("Password non spostata (resta nel vecchio file finché non si può spostare): {f}"));
            }
            if changed {
                store.save();
            }
        }
        // old clear passwords waiting for the master password: asked now, so they leave the file
        let ask_unlock = !store.unsaved_pw.is_empty() && crate::secrets::uses_file() && crate::secrets::file_store().is_locked();
        if store.max_rows == 0 {
            store.max_rows = model::DEFAULT_MAX_ROWS;
        }
        if store.next_id == 0 {
            store.next_id = 1;
        }
        if store.connections.is_empty() {
            let id = store.next_id;
            store.next_id += 1;
            if let Some(c) = crate::sample::sample_connection(id) {
                store.connections.push(c);
            }
            store.save();
        }
        // in screenshot mode the window always uses the light look, so checks compare like for like
        // (test aid: a demo name ending in "-dark" photographs the dark theme)
        let mode = if screenshot.is_some() {
            if demo.as_deref().is_some_and(|d| d.ends_with("-dark")) { "scuro".to_string() } else { "chiaro".to_string() }
        } else {
            store.theme.clone()
        };
        theme::install_fonts(&cc.egui_ctx);
        theme::apply(&cc.egui_ctx, &mode);
        // "auto": whatever the system shows now (egui keeps following it afterwards)
        let dark = cc.egui_ctx.theme() == egui::Theme::Dark;
        crate::applog::write(&format!(
            "Tema: {mode} → {} (il sistema indica: {})",
            if dark { "scuro" } else { "chiaro" },
            match cc.egui_ctx.system_theme() {
                Some(egui::Theme::Dark) => "scuro",
                Some(egui::Theme::Light) => "chiaro",
                None => "non rilevabile",
            }
        ));
        // database logos: decoded once, here
        crate::logos::load(&cc.egui_ctx);
        let (tx, rx) = channel();
        let (upd_tx, upd_rx) = channel();
        let check_mode = screenshot.is_some() || demo.is_some();
        // screenshot and demo runs neither restore nor write the person's saved tabs
        let session_enabled = !look_only;
        // every system checks (unless turned off in Preferenze > Generale); Windows then installs,
        // macOS and Linux open their download
        if !check_mode && store.check_updates {
            update::check(upd_tx.clone(), cc.egui_ctx.clone(), false);
        }
        // the snippets (screenshot and demo runs never write their file)
        let mut snippets = crate::snippets::Library::load();
        snippets.no_save = look_only;
        snippets.save_if_new();
        // the query history (screenshot and demo runs keep theirs in memory only)
        let hist_file = (!look_only).then(crate::history::path);
        let mut history = crate::history::History::open(hist_file, store.history_keep(), Some(cc.egui_ctx.clone()));
        // versions before 0.8.0 kept up to 200 queries in connections.json: they move to history.db
        if !store.history.is_empty() && history.available() {
            let old = crate::history::from_old(&store.history, |n| store.connections.iter().find(|c| c.name == n).map(|c| c.id));
            crate::applog::write(&format!("Cronologia: {} query spostate da connections.json in history.db", old.len()));
            history.add(old);
            store.history.clear();
            store.save();
        }
        let mut app = Self {
            p: theme::palette(dark),
            store,
            title,
            live: HashMap::new(),
            tree: HashMap::new(),
            selected: None,
            filter: String::new(),
            tabs: Vec::new(),
            active_tab: 0,
            next_tab: 1,
            tx,
            rx,
            wizard: None,
            show_left: true,
            show_right: true,
            show_files: true,
            right_tab: RightTab::Details,
            details: None,
            toasts: Vec::new(),
            screenshot,
            frame_no: 0,
            shot_requested: false,
            shot_done: Arc::new(AtomicBool::new(false)),
            instance,
            raise: 0,
            about_open: false,
            prefs_open: false,
            prefs_section: 0,
            drivers_open: false,
            confirm_delete: None,
            pw_prompt: None,
            ssh_prompt: None,
            folder_edit: None,
            folder_delete: None,
            conn_export: None,
            conn_import: None,
            conn_import_pw: None,
            unlock: if ask_unlock { Some((None, String::new(), None)) } else { None },
            pw_warn: None,
            master_dlg: None,
            create_db: None,
            create_user: None,
            import: None,
            dash: None,
            drop_obj: None,
            rename: None,
            drivers_filter: String::new(),
            value_view: None,
            scripts: Vec::new(),
            pending_history: HashMap::new(),
            history,
            hist: HistPanel::default(),
            hist_db: HashMap::new(),
            focus_filter: false,
            demo_edit: false,
            demo_long: false,
            demo_multi: false,
            demo_suggest: false,
            demo_follow: false,
            demo_docs: None,
            pending_follow: None,
            names: HashMap::new(),
            upd_tx,
            upd_rx,
            upd_release: None,
            upd_busy: false,
            upd_popup: false,
            check_mode,
            risk_confirm: None,
            session_enabled,
            session_last: String::new(),
            session_next: 0.0,
            session_error: None,
            next_run: 1,
            demo_runs: None,
            dbv_import: None,
            dbv_summary: None,
            frame_seen: 0,
            theme_fallback_logged: false,
            cert_dlg: None,
            plain_dlg: None,
            plain_once: HashMap::new(),
            ssh_key_dlg: None,
            last_used: HashMap::new(),
            licenses: None,
            diag: None,
            gfx,
            cert_notice: None,
            ddl_preview: None,
            struct_dlg: None,
            close_ask: None,
            tree_active: false,
            demo_menu: None,
            demo_struct: None,
            demo_click: None,
            demo_suggest_long: false,
            demo_deb: false,
            snippets,
            snip_search: String::new(),
            snip_dlg: None,
            snip_delete: None,
            conn_import_snippets: true,
            palette: None,
            reveal: false,
        };
        // 0.6.1: once, the connections made earlier that accept any certificate (their
        // behaviour isn't changed by itself, so nothing stops working)
        // (screenshot runs only when they use their own data folder, to photograph it; they
        // don't save that it was seen)
        let own_folder = std::env::var_os("DBNOVA_DATA_DIR").is_some_and(|v| !v.is_empty());
        if !app.store.cert_notice_seen && (!app.check_mode || (app.screenshot.is_some() && own_folder)) {
            let ids: Vec<u64> = app.store.connections.iter().filter(|c| c.insecure_tls()).map(|c| c.id).collect();
            if !ids.is_empty() {
                app.cert_notice = Some((ids, false));
            }
            app.store.cert_notice_seen = true;
            app.store.save();
        }
        app.refresh_scripts();
        if app.session_enabled && app.store.restore_tabs {
            app.restore_session();
        } else if app.session_enabled {
            // the option is off: no SQL is left on the disk
            crate::session::clear();
        }
        // the sample database opens expanded when it's the only connection
        // (not when tabs came back from the last session: nothing connects by itself then)
        if app.tabs.is_empty() && app.store.connections.len() == 1 && app.store.connections[0].sample {
            let id = app.store.connections[0].id;
            app.selected = Some((id, vec![]));
            app.toggle_expand(&cc.egui_ctx, id, vec![], Some(true));
        }
        app.start_demo(&cc.egui_ctx, demo.as_deref().map(|d| d.trim_end_matches("-dark")));
        // files from the command line, after the restored tabs (so theirs is the one in front)
        app.open_paths(&cc.egui_ctx, files);
        // from now on, later starts on this data folder reach this window
        if let Some(i) = &app.instance {
            i.attach(&cc.egui_ctx);
        }
        app
    }

    /// Test aid for screenshots: opens one screen at start.
    pub(super) fn start_demo(&mut self, ctx: &egui::Context, demo: Option<&str>) {
        match demo {
            Some("wizard") => self.wizard = Some(Wizard::new()),
            Some(v) if v.starts_with("struct-") || v.starts_with("long-") || v == "about" || v.starts_with("env-") => self.struct_demo(ctx, v),
            // test aid: "Tenta di stabilire una connessione" already pressed (sample SQLite / a closed port)
            Some(v @ ("wizard-test" | "wizard-test-fail")) => {
                let ok = v == "wizard-test";
                let mut w = Wizard::new();
                w.chosen = Some(if ok { "sqlite" } else { "postgres" });
                w.cfg = ConnectionConfig::for_driver(model::driver(if ok { "sqlite" } else { "postgres" }));
                if ok {
                    w.cfg.file_path = crate::sample::ensure_sample().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
                } else {
                    w.cfg.host = "127.0.0.1".into();
                    w.cfg.port = 1;
                    w.cfg.password = "x".into();
                    w.cfg.connect_timeout_ms = 2000;
                }
                w.step = 2;
                w.testing = true;
                let mut cfg = w.cfg.for_connecting();
                cfg.id = u64::MAX;
                db::test_connection(cfg, self.tx.clone(), ctx.clone());
                self.wizard = Some(w);
            }
            // test aid: the export window with "Includi le password" ticked
            // test aid: a few queries run on the sample database, then Finestra > Cronologia
            Some("history") => {
                let Some(id) = self.store.connections.iter().find(|c| c.sample).map(|c| c.id) else { return };
                for text in ["SELECT COUNT(*) AS n FROM album_summary;\nSELECT 1 AS uno;", "SELECT * FROM tabella_che_non_esiste", "CREATE USER mario IDENTIFIED BY 'segreta'"] { // i18n:ok, demo
                    let i = self.new_tab("Demo".into(), Some(id), TabKind::Script, text.into());
                    self.run_text(ctx, i, text.into(), true);
                }
                self.show_history();
                self.hist.focus_search = false;
            }
            // test aid: Ctrl+P with a search typed, on the sample database (connected, read-only)
            Some(v @ ("palette" | "palette-empty" | "palette-ro")) => {
                let Some(id) = self.store.connections.iter().find(|c| c.sample).map(|c| c.id) else { return };
                if let Some(c) = self.store.connections.iter_mut().find(|c| c.id == id) {
                    c.read_only = true;
                }
                self.selected = Some((id, vec![]));
                self.toggle_expand(ctx, id, vec![], Some(true));
                self.store.palette_recent = vec![format!("conn:{id}"), "cmd:Prefs".into()];
                self.toggle_palette(ctx);
                if v == "palette-ro" {
                    self.selected = Some((id, vec![Seg::new(NodeKind::Folder, "tables"), Seg::new(NodeKind::Table, "albums")]));
                    self.palette = None;
                    self.toggle_palette(ctx);
                }
                if let Some(st) = self.palette.as_mut() {
                    match v {
                        "palette" => st.set_query("alb"),
                        "palette-ro" => st.set_query("tabella"), // i18n:ok, demo
                        _ => {}
                    }
                }
            }
            Some("conn-export") => {
                // two connections ticked out of all, passwords included
                let mut e = ConnExport::new(self.store.connections.iter().take(2).map(|c| c.id));
                e.include_passwords = true;
                e.pw1 = "esempio-123".into();
                e.pw2 = "esempio-123".into();
                self.conn_export = Some(e);
            }
            // test aid: a protected file asking its password
            Some("conn-import-pw") => {
                self.conn_import_pw = Some(("connessioni-team.dbnova".into(), String::new(), String::new(), None));
            }
            // test aid: the import list, with one connection that already exists here
            Some("conn-import") => {
                let folders = vec![
                    model::Folder { id: 1, name: "Produzione".into(), parent: None, open: true },
                    model::Folder { id: 2, name: "Europa".into(), parent: Some(1), open: true },
                ];
                let mut conns = Vec::new();
                for (i, (name, drv, host, folder)) in [
                    ("Ordini Europa", "postgres", "ordini.eu.example.internal", Some(2)),
                    ("Clienti Europa", "mysql", "clienti.eu.example.internal", Some(2)),
                    ("Catalogo prodotti", "mongodb", "catalogo.example.internal", Some(1)),
                    ("Cosmos DB analisi marketing", "cosmos", "analisi.mongo.cosmos.azure.example.com", None),
                ]
                .into_iter()
                .enumerate()
                {
                    let mut c = ConnectionConfig::for_driver(model::driver(drv));
                    c.id = 100 + i as u64;
                    c.name = name.into();
                    c.host = host.into();
                    c.folder = folder;
                    conns.push(c);
                }
                // one of the connections already here, to show the duplicate choice
                if let Some(c) = self.store.connections.iter().find(|c| !c.sample).cloned() {
                    conns.push(ConnectionConfig { id: 200, password: String::new(), ..c });
                }
                // and a snippet of the team
                let snip = crate::snippets::Snippet { name: "Ordini aperti".into(), abbrev: "ordap".into(), text: "SELECT *\nFROM ordini\nWHERE stato = 'A'${cursore};".into(), scope: "sql".into(), ..Default::default() };
                if let Ok(text) = crate::transfer::export(&folders, &conns, &[snip], None, 1000) {
                    self.open_conn_bundle(ctx, "connessioni-team.dbnova".into(), text, None);
                }
            }
            // test aid: folders in the tree (in memory only), "folders-filter" also types a filter
            Some(v @ ("folders" | "folders-filter")) => {
                let prod = self.store.new_folder("Produzione", None);
                let eu = self.store.new_folder("Europa", Some(prod));
                let test = self.store.new_folder("Test e sviluppo", None);
                let _archive = self.store.new_folder("Archivio", None);
                if let Some(f) = self.store.folders.iter_mut().find(|f| f.id == test) {
                    f.open = false;
                }
                // some in an environment: its stripe follows the indent of the row
                for (name, drv, host, folder, env) in [
                    ("Ordini Europa", "postgres", "ordini.eu.example.internal", Some(eu), "prod"),
                    ("Clienti Europa", "mysql", "clienti.eu.example.internal", Some(eu), ""),
                    ("Catalogo prodotti", "mongodb", "catalogo.example.internal", Some(prod), "staging"),
                    ("Contabilità", "sqlserver", "contabilita.example.internal", Some(prod), ""), // i18n:ok, demo
                    ("Prove locali", "postgres", "localhost", Some(test), "dev"),
                    ("Magazzino", "mysql", "magazzino.example.internal", None, "dev"),
                ] {
                    let mut c = ConnectionConfig::for_driver(model::driver(drv));
                    c.id = self.store.next_id;
                    self.store.next_id += 1;
                    c.name = name.into();
                    c.host = host.into();
                    c.folder = folder;
                    c.environment = env.into();
                    self.store.connections.push(c);
                }
                if v == "folders-filter" {
                    self.filter = "europa".into();
                }
            }
            // test aid: connections with long names (in memory only: screenshot runs never save)
            Some("longnames") => {
                let mut ids = Vec::new();
                for (name, host, drv) in [
                    ("Produzione Europa – database clienti e ordini storici 2019-2025", "db-clienti-ordini-storici.eu-west.example.internal", "postgres"),
                    ("Cosmos DB analisi marketing", "analisi-marketing-prod.mongo.cosmos.azure.example.com", "cosmos"),
                ] {
                    let mut c = ConnectionConfig::for_driver(model::driver(drv));
                    c.id = self.store.next_id;
                    self.store.next_id += 1;
                    c.name = name.into();
                    c.host = host.into();
                    ids.push(c.id);
                    self.store.connections.push(c);
                }
                self.selected = Some((ids[0], vec![]));
                let i = self.new_tab(
                    "<Produzione Europa – database clienti e ordini storici 2019-2025> Script-1".into(),
                    Some(ids[0]),
                    TabKind::Script,
                    String::new(),
                );
                self.active_tab = i;
            }
            // test aid: the database list scrolled down (wizard-scroll1, wizard-scroll2…)
            Some(v) if v.starts_with("wizard-scroll") => {
                let page: f32 = v.trim_start_matches("wizard-scroll").parse().unwrap_or(1.0);
                let mut w = Wizard::new();
                w.demo_scroll = Some(page * 366.0);
                self.wizard = Some(w);
            }
            // test aid: connections in three environments (in memory only), a production script tab;
            // "confirm-update" also runs an UPDATE without WHERE, so the confirmation shows
            Some(v @ ("prod" | "confirm-update")) => {
                if let Some(base) = self.store.connections.iter().find(|c| c.sample).cloned() {
                    let mut prod_id = 0;
                    for (name, env) in [("Vendite Europa", "prod"), ("Vendite – collaudo", "staging"), ("Prove locali", "dev")] {
                        let mut c = base.clone();
                        c.id = self.store.next_id;
                        self.store.next_id += 1;
                        c.name = name.into();
                        c.environment = env.into();
                        c.sample = false;
                        if env == "prod" {
                            prod_id = c.id;
                        }
                        self.store.connections.push(c);
                    }
                    self.selected = Some((prod_id, vec![]));
                    let i = self.new_tab("<Vendite Europa> Script-1".into(), Some(prod_id), TabKind::Script, "-- prezzi aggiornati per il 2025\nUPDATE albums SET year = 2025;\n".into()); // i18n:ok, demo
                    if v == "confirm-update" {
                        self.run_tab(ctx, i, true);
                    }
                }
            }
            // test aid: a read-only connection refusing a DELETE before sending it
            Some("ro-block") => {
                if let Some(mut c) = self.store.connections.iter().find(|c| c.sample).cloned() {
                    c.id = self.store.next_id;
                    self.store.next_id += 1;
                    c.name = "Archivio (sola lettura)".into(); // i18n:ok, demo
                    c.read_only = true;
                    c.environment = "staging".into();
                    c.sample = false;
                    let id = c.id;
                    self.store.connections.push(c);
                    self.selected = Some((id, vec![]));
                    let i = self.new_tab("<Archivio> Script-1".into(), Some(id), TabKind::Script, "SELECT * FROM albums;\n/* pulizia */ DELETE FROM albums WHERE year < 1990;\n".into());
                    self.run_tab(ctx, i, true);
                }
            }
            // test aid: three tabs saved as a session and restored from it, in memory (screenshot
            // and demo runs never write session.json)
            Some("session-write") => {
                if let Some(c) = self.store.connections.iter().find(|c| c.sample).map(|c| (c.id, c.name.clone())) {
                    let i = self.new_tab(format!("<{}> Script-1", c.1), Some(c.0), TabKind::Script, "SELECT title, year\nFROM albums\nWHERE year > 1990\nORDER BY year DESC;\n".into());
                    self.tabs[i].cursor = 37;
                    self.tabs[i].dirty = true;
                    self.new_tab(format!("<{}> Script-2", c.1), Some(c.0), TabKind::Script, "SELECT COUNT(*) AS brani FROM tracks;\n".into());
                    self.new_tab("albums".into(), Some(c.0), TabKind::Data { path: vec![Seg::new(NodeKind::Folder, "tables"), Seg::new(NodeKind::Table, "albums")] }, String::new());
                    self.active_tab = 0;
                    let json = serde_json::to_string(&self.session_snapshot()).unwrap_or_default();
                    if let Ok(saved) = serde_json::from_str::<crate::session::Saved>(&json) {
                        self.tabs.clear();
                        self.restore_from(saved);
                    }
                }
            }
            // test aid: a long query on the sample database, photographed while it runs
            // ("running"), or stopped by a 2-second time limit ("timeout"), or by Annulla ("cancel")
            Some(v @ ("running" | "timeout" | "cancel")) => {
                if let Some(c) = self.store.connections.iter().find(|c| c.sample).map(|c| (c.id, c.name.clone())) {
                    if v == "timeout" {
                        self.store.query_timeout_secs = 2;
                    }
                    let q = "-- conta fino a 500 milioni: ci mette un po'\nWITH RECURSIVE n(x) AS (\n  SELECT 1 UNION ALL SELECT x + 1 FROM n WHERE x < 500000000\n)\nSELECT count(*) FROM n;\n"; // i18n:ok, demo
                    let i = self.new_tab(format!("<{}> Script-1", c.1), Some(c.0), TabKind::Script, q.into());
                    self.selected = Some((c.0, vec![]));
                    self.run_tab(ctx, i, true);
                    self.demo_runs = Some(v.to_string());
                }
            }
            // test aid: a made-up DBeaver workspace with two projects, in the temp folder
            Some("dbeaver") => {
                let ws = std::env::temp_dir().join("dbnova-demo-dbeaver").join("workspace6");
                let general = r#"{"folders": {"Produzione": {}, "Produzione/Europa": {"parent": "Produzione"}},
                  "connections": {
                    "postgres-jdbc-1": {"provider": "postgresql", "driver": "postgres-jdbc", "name": "Ordini Europa", "folder": "Produzione/Europa",
                      "configuration": {"host": "ordini.eu.example.internal", "port": "5432", "database": "ordini", "type": "prod", "user": "app"}},
                    "mysql8-2": {"provider": "mysql", "driver": "mysql8", "name": "Clienti", "folder": "Produzione",
                      "configuration": {"host": "clienti.example.internal", "port": "3306", "type": "prod"}},
                    "oracle-3": {"provider": "oracle", "driver": "oracle_thin", "name": "Vecchio ERP", "configuration": {"host": "erp.example.internal", "port": "1521"}},
                    "sqlite-4": {"provider": "generic", "driver": "sqlite_jdbc", "name": "Database di esempio (SQLite)", "configuration": {"url": "jdbc:sqlite:C:/dati/esempio.sqlite"}}
                  }}"#;
                // i18n:ok, demo
                let analisi = r#"{"connections": {
                    "mssql-1": {"provider": "sqlserver", "driver": "mssql_jdbc_ms_new", "name": "Contabilità", "configuration": {"url": "jdbc:sqlserver://conta.example.internal:1433;databaseName=conti", "type": "test"}},
                    "mongo-2": {"provider": "mongodb", "driver": "mongodb", "name": "Catalogo prodotti", "configuration": {"host": "catalogo.example.internal", "port": "27017"}}
                  }}"#;
                for (proj, text) in [("General", general), ("Analisi", analisi)] {
                    let d = ws.join(proj).join(".dbeaver");
                    let _ = std::fs::create_dir_all(&d);
                    let _ = std::fs::write(d.join("data-sources.json"), text);
                }
                self.open_dbeaver_files(crate::dbeaver::files_in(&ws), vec![ws.clone()]);
            }
            // test aid: the Preferences window, with the theme set to follow the system
            // ("prefs-cronologia", "prefs-password"… open that section; "…-dark" keeps the dark theme)
            Some(v) if v == "prefs" || v.starts_with("prefs-") => {
                if ctx.theme() != egui::Theme::Dark {
                    self.set_theme(ctx, "auto");
                }
                self.prefs_open = true;
                let want = v.trim_start_matches("prefs").trim_start_matches('-');
                self.prefs_section = PREF_SECTIONS.iter().position(|s| s.0.starts_with(want)).unwrap_or(0);
            }
            // test aid: a connection whose server was stopped while a query ran (the reply the
            // connection's thread sends when it can't reconnect)
            Some("lost") => {
                if let Some((id, name)) = self.store.connections.iter().find(|c| c.kind == DriverKind::MySql).map(|c| (c.id, c.name.clone())) {
                    self.live.insert(id, Live { worker: None, state: ConnState::Connected, version: "MySQL 8.4.3".into(), error: None, plain: false, after_lost: false });
                    self.selected = Some((id, vec![]));
                    let i = self.new_tab(format!("<{name}> Script-1"), Some(id), TabKind::Script, "SELECT * FROM ordini\nWHERE stato = 'aperto';\n".into());
                    self.tabs[i].running = true;
                    let raw = "DriverError { CodecError { IO error: Connessione interrotta dal software del computer host. (os error 10053) } }".to_string();
                    let _ = self.tx.send(Reply::Lost { conn: id, error: raw });
                }
            }
            // test aid: a real failed connection (nothing listens on localhost:1), shown with its
            // details open
            Some("error") => {
                let mut c = ConnectionConfig::for_driver(model::driver("postgres"));
                c.id = self.store.next_id;
                self.store.next_id += 1;
                c.name = "Magazzino".into();
                c.host = "localhost".into();
                c.port = 1;
                c.connect_timeout_ms = 2000;
                c.save_password = true;
                let id = c.id;
                self.store.connections.push(c);
                self.selected = Some((id, vec![]));
                let i = self.new_tab("<Magazzino> Script-1".into(), Some(id), TabKind::Script, "SELECT * FROM articoli;\n".into());
                DETAILS_OPEN.store(true, Ordering::Relaxed);
                self.run_tab(ctx, i, true);
                self.demo_runs = Some("timeout".into());
            }
            // test aid: Aiuto > Copia diagnostica
            Some("diagnostica") => self.open_diagnostics(ctx),
            // test aid: the third-party licences, searched for "rustls" ("licenses") or "dbeaver"
            Some(v @ ("licenses" | "licenses-dbeaver")) => {
                self.about_open = true;
                let search = if v == "licenses" { "rustls" } else { "dbeaver" };
                self.licenses = Some(LicensesDlg { search: search.into(), found: Vec::new(), last: "\u{0}".into(), selected: 0 });
            }
            // test aid: the certificate window, with the certificate generated only for the tests
            // (tests/data/README.md)
            // "Connessione non cifrata" ("-dark": the same in the dark theme)
            Some("plain-dialog") | Some("plain-dialog-dark") => {
                let target = self.store.connections.iter().find(|c| c.kind == DriverKind::Postgres).map(|c| (c.id, c.name.clone()));
                if let Some((id, name)) = target {
                    self.plain_dlg = Some(PlainDlg { target: CertFor::Conn(id), name, error: crate::db::plain_ask_error("error performing TLS handshake: server does not support TLS") });
                }
            }
            Some("cert-dialog") => {
                use base64::Engine;
                let pem = std::fs::read_to_string("tests/data/sample-cert.pem").unwrap_or_default();
                let der = base64::engine::general_purpose::STANDARD.decode(pem.lines().filter(|l| !l.starts_with("-----")).collect::<String>()).unwrap_or_default();
                let target = self.store.connections.iter().find(|c| c.kind == DriverKind::Postgres).map(|c| (c.id, c.name.clone()));
                if let Some((id, name)) = target {
                    let mut info = crate::db::tls::describe(&der, "db.example.test");
                    info.can_pin = true;
                    self.cert_dlg = Some(CertDlg {
                        target: CertFor::Conn(id),
                        name,
                        info,
                        error: "error performing TLS handshake: certificate verify failed: self-signed certificate (os error -2146762487)".into(),
                        confirm_any: false,
                    });
                }
            }
            // test aid: the connection window on the SSH tab (key login, a server key accepted,
            // "Dimentica chiave" pressed)
            Some("wizard-ssh") => {
                let mut w = Wizard::new();
                w.chosen = Some("postgres");
                w.cfg = ConnectionConfig::for_driver(model::driver("postgres"));
                w.cfg.ssh = model::SshTunnel {
                    enabled: true,
                    host: "bastion.example.com".into(),
                    user: "deploy".into(),
                    auth: model::SshAuth::Key,
                    key_path: "C:\\Users\\utente\\.ssh\\id_ed25519".into(),
                    host_key: Some("SHA256:lMtNsaCFv29lgVcES5yuo9xP9nN1x7bUkY0Q1E9Pubc".into()),
                    host_key_type: "ssh-ed25519".into(),
                    ..Default::default()
                };
                w.confirm_forget_key = true;
                w.step = 2;
                w.tab = 2;
                self.wizard = Some(w);
            }
            // test aid: the SSH server key window, unknown or changed
            Some(v @ ("ssh-key-new" | "ssh-key-changed")) => {
                let target = self.store.connections.iter().find(|c| c.kind == DriverKind::Postgres).map(|c| (c.id, c.name.clone())).or(Some((0, "Ordini".into())));
                if let Some((id, name)) = target {
                    let changed = (v == "ssh-key-changed").then(|| tf!("la connessione aveva accettato {impronta}", impronta = "SHA256:eHfEXiwf7Uox8BYBVKTkXXc8ZxT1nkQFvf7/PG8TmoU"));
                    self.ssh_key_dlg = Some(SshKeyDlg {
                        target: CertFor::Conn(id),
                        name,
                        info: crate::db::ssh::HostKeyInfo {
                            host: "bastion.example.com:22".into(),
                            key_type: "ssh-ed25519".into(),
                            fingerprint: "SHA256:lMtNsaCFv29lgVcES5yuo9xP9nN1x7bUkY0Q1E9Pubc".into(),
                            changed,
                        },
                    });
                }
            }
            // test aid: the notice shown once after the update (two connections accepting any certificate)
            Some("cert-notice") => {
                let mut ids = Vec::new();
                for c in self.store.connections.iter_mut().filter(|c| !c.kind.is_file()).take(2) {
                    c.trust_server_cert = true;
                    ids.push(c.id);
                }
                self.cert_notice = Some((ids, false));
            }
            Some("drivers") => self.drivers_open = true,
            Some("createdb") => {
                let target = self.store.connections.iter().find(|c| matches!(c.kind, DriverKind::MySql | DriverKind::Postgres)).map(|c| (c.id, c.kind));
                let (id, kind) = target.unwrap_or((0, DriverKind::MySql));
                self.open_create_db(id, kind, vec![Seg::new(NodeKind::Folder, "databases")], None);
                if let Some(cd) = &mut self.create_db {
                    cd.name = "negozio".into();
                }
            }
            // test aid: a made-up newer release, popup open ("update") or already closed
            // ("update-later"); "update-deb" as a copy installed from the Linux .deb sees it
            Some(v @ ("update" | "update-later" | "update-deb")) => {
                let deb = v == "update-deb";
                self.upd_release = Some(update::Release {
                    version: "9.9.9".into(),
                    url: "https://example.invalid/Dbnova-Setup-9.9.9.exe".into(),
                    sha256: None,
                    notes: Some("• Finestra di aggiornamento al centro dello schermo\n• Collegamenti cliccabili sulle chiavi esterne\n• Correzioni varie".into()), // i18n:ok, demo
                    notes_en: Some("• Update window in the middle of the screen\n• Clickable links on foreign keys\n• Various fixes".into()),
                    platforms: deb.then(|| {
                        let asset = |url: &str| update::Asset { url: url.into(), sha256: None };
                        HashMap::from([
                            ("linux-x64".to_string(), asset("https://example.invalid/Dbnova-9.9.9-linux-x86_64.tar.gz")),
                            (update::DEB_KEY.to_string(), asset("https://example.invalid/dbnova_9.9.9_amd64.deb")),
                        ])
                    }),
                });
                self.upd_popup = v != "update-later";
                self.demo_deb = deb;
                self.check_mode = false;
            }
            // test aids, "Connetti tramite": Host → URL (the address made from the fields), URL →
            // Host refused (parts the fields can't hold), URL → Host done (with a setting moved)
            Some(v @ ("wizard-url" | "wizard-url-mongo" | "wizard-url-host")) => {
                let (id, url) = match v {
                    "wizard-url" => ("postgres", ""),
                    "wizard-url-mongo" => ("mongodb", "mongodb://lettore@db1.example.internal:27017,db2.example.internal:27017/vendite?replicaSet=rs0&appName=report"),
                    _ => ("postgres", "postgresql://lettore@pg.example.internal:5433/ordini?sslmode=require"),
                };
                let mut w = Wizard::new();
                w.chosen = Some(id);
                w.cfg = ConnectionConfig::for_driver(model::driver(id));
                w.step = 2;
                if url.is_empty() {
                    w.cfg.host = "pg.example.internal".into();
                    w.cfg.database = "ordini".into();
                    w.cfg.user = "lettore".into();
                    w.cfg.password = "prova".into();
                    w.set_use_url(true);
                } else {
                    w.cfg.use_url = true;
                    w.cfg.url = url.into();
                    w.set_use_url(false);
                }
                self.wizard = Some(w);
            }
            Some("wizard2") => {
                let mut w = Wizard::new();
                w.chosen = Some("mongodb");
                self.wizard = Some(w);
                if let Some(w) = &mut self.wizard {
                    w.cfg = ConnectionConfig::for_driver(model::driver("mongodb"));
                    w.step = 2;
                }
            }
            // test aids: snippets in the suggestions / a snippet just written / the snippet window;
            // Editor SQL > Formatta on SQL and on MongoDB commands
            Some(v @ ("snippets" | "snippet-session" | "snippet-edit" | "format" | "format-mongo")) => {
                let mongo = v == "format-mongo";
                let c = if mongo {
                    let id = self.store.next_id;
                    self.store.next_id += 1;
                    self.store.connections.push(ConnectionConfig { id, name: "Catalogo".into(), kind: DriverKind::MongoDb, host: "localhost".into(), port: 27017, ..Default::default() });
                    Some(id)
                } else {
                    self.store.connections.iter().find(|c| c.sample).map(|c| c.id)
                };
                let text = match v {
                    "snippets" => "-- abbreviazione + Tab, oppure dai suggerimenti\nsel", // i18n:ok, demo
                    "format" => "select a.title, count(*) as brani, `status`, [Order Details].[Unit Price] from albums a join tracks t on t.album_id = a.id -- brani\nwhere a.year between 1990 and 1999 and a.title not like 'The%' and exists (select 1 from artists r where r.id = a.artist_id) group by a.title order by brani desc limit 10;\nupdate albums set title = 'Nuovo' where id = 3", // i18n:ok, demo
                    "format-mongo" => "use shop\ndb.orders.aggregate([{$match:{status:'A',total:{$gte:100}}},{$group:{_id:'$cust',sum:{$sum:'$total'}}},{$sort:{sum:-1}}])\ndb.users.find({name:'Anna',age:{$gt:30}}).sort({age:-1}).limit(5)",
                    _ => "",
                };
                let i = self.new_tab("Script-1".into(), c, TabKind::Script, text.into());
                self.active_tab = i;
                self.show_right = true;
                self.right_tab = RightTab::Snippets;
                let kind = c.and_then(|c| self.conn(c)).map(|c| c.kind);
                match v {
                    "snippets" => {
                        let t = &mut self.tabs[i];
                        t.cursor = t.text.chars().count();
                        let base = crate::complete::suggest(&t.text, t.cursor, false, &db::Names::default(), "", false);
                        if let Some((start, items)) = crate::complete::with_snippets(&t.text, t.cursor, base, &self.snippets, kind, false) {
                            t.ac = Some(Ac { start, cursor: t.cursor, items, sel: 0 });
                        }
                        self.snip_search = "sel".into();
                    }
                    "snippet-session" => {
                        if let Some(s) = self.snippets.find_abbrev("upd", kind).cloned() {
                            snippets::insert_snippet(ctx, &mut self.tabs[i], 0, 0, &s);
                        }
                    }
                    "snippet-edit" => self.snippet_from_text("SELECT *\nFROM ordini\nWHERE stato = ${stato}${cursore};".into()),
                    _ => {
                        self.format_active(ctx);
                        self.show_right = false;
                    }
                }
            }
            Some("suggest") => {
                if let Some(c) = self.store.connections.iter().find(|c| c.sample).map(|c| c.id) {
                    self.selected = Some((c, vec![]));
                    self.new_tab("Script-1".into(), Some(c), TabKind::Script, "SELECT a.title, a.\nFROM albums a\nWHERE a.year > 1990".into());
                    self.ensure_worker(ctx, c);
                    self.demo_suggest = true;
                }
            }
            Some(v @ ("data" | "value" | "props" | "diagram" | "multi" | "fk" | "fk-follow" | "rows" | "rows-json")) => {
                if let Some(c) = self.store.connections.iter().find(|c| c.sample).map(|c| c.id) {
                    self.selected = Some((c, vec![]));
                    let path = vec![Seg::new(NodeKind::Folder, "tables"), Seg::new(NodeKind::Table, "albums")];
                    self.toggle_expand(ctx, c, vec![Seg::new(NodeKind::Folder, "tables")], Some(true));
                    self.open_data(ctx, c, path);
                    let t = self.tabs.len() - 1;
                    self.tabs[t].sub = match v {
                        "props" => DataView::Properties,
                        "diagram" => DataView::Diagram,
                        _ => DataView::Data,
                    };
                    self.tabs[t].grid.view = match v {
                        "rows" => DocView::List,
                        "rows-json" => DocView::Json,
                        _ => self.tabs[t].grid.view,
                    };
                    self.demo_edit = v == "data" || v == "value";
                    self.demo_long = v == "value";
                    if self.demo_long {
                        self.tabs[t].show_value = true;
                    }
                    self.demo_multi = v == "multi";
                    self.demo_follow = v == "fk-follow";
                }
            }
            // test aid: the import dialog for the sample albums table, with a made-up CSV file
            Some("import") => {
                if let Some(c) = self.store.connections.iter().find(|c| c.sample).map(|c| c.id) {
                    let file = std::env::temp_dir().join("dbnova-demo-album.csv");
                    let _ = std::fs::write(&file, "album_id;title;artist_id;year;note\n101;Lumi di marzo;1;2021;\n102;Strade d'acqua;2;2019;edizione speciale\n103;Vento basso;3;;\n"); // i18n:ok, demo
                    let path = vec![Seg::new(NodeKind::Folder, "tables"), Seg::new(NodeKind::Table, "albums")];
                    self.selected = Some((c, vec![]));
                    self.open_import(c, path, DriverKind::Sqlite, "albums", false, file.clone());
                }
            }
            // test aid: the same file as a new table of the sample database
            Some("import-new") => {
                if let Some(c) = self.store.connections.iter().find(|c| c.sample).map(|c| c.id) {
                    let file = std::env::temp_dir().join("dbnova-demo-ristampe.csv");
                    let _ = std::fs::write(&file, "codice;titolo;prezzo;anno;note\n007;Lumi di marzo;12.5;2021;\n012;Strade d'acqua;9;2019;edizione speciale\n"); // i18n:ok, demo
                    self.selected = Some((c, vec![]));
                    self.open_import(c, vec![Seg::new(NodeKind::Folder, "tables")], DriverKind::Sqlite, "Database di esempio", true, file); // i18n:ok, demo
                }
            }
            // test aid: the live dashboard of the first MongoDB / server connection, sampled fast
            Some(v @ ("dashboard" | "dashboard-sql")) => {
                let want_mongo = v == "dashboard";
                let c = self.store.connections.iter().find(|c| if want_mongo { c.kind.is_mongo() } else { matches!(c.kind, DriverKind::Postgres | DriverKind::MySql) }).map(|c| c.id);
                if let Some(c) = c {
                    self.selected = Some((c, vec![]));
                    self.open_dashboard(ctx, c);
                    if let Some(d) = &mut self.dash {
                        d.interval = 0.05;
                    }
                }
            }
            // test aid: documents of dbnova_demo.clienti on the first MongoDB connection
            Some(v @ ("docs" | "docs-json" | "docs-edit" | "docs-table")) => {
                if let Some(c) = self.store.connections.iter().find(|c| c.kind.is_mongo()).map(|c| c.id) {
                    self.selected = Some((c, vec![]));
                    self.toggle_expand(ctx, c, vec![], Some(true));
                    self.open_data(ctx, c, vec![Seg::new(NodeKind::Database, "dbnova_demo"), Seg::new(NodeKind::Collection, "clienti")]);
                    let t = self.tabs.len() - 1;
                    self.tabs[t].grid.view = match v {
                        "docs-json" => DocView::Json,
                        "docs-table" => DocView::Table,
                        _ => DocView::List,
                    };
                    self.demo_docs = Some(v.to_string());
                }
            }
            _ => {}
        }
    }

    pub(super) fn screenshot_logic(&mut self, ctx: &egui::Context) {
        let Some(path) = self.screenshot.clone() else { return };
        self.frame_no += 1;
        ctx.request_repaint();
        if self.shot_done.load(Ordering::SeqCst) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        // a connection test still running: wait for its answer (but not for ever)
        // (then 30 more frames, so the result has scrolled into view)
        if self.wizard.as_ref().is_some_and(|w| w.testing) && ctx.input(|i| i.time) < 20.0 {
            self.frame_no = self.frame_no.min(90);
        }
        // query demos: photographed after 3 s of running, or once the query has stopped
        if let Some(v) = self.demo_runs.clone() {
            let running = self.tabs.iter().find(|t| t.running).and_then(|t| t.run_started.map(|s| s.elapsed().as_secs_f64()));
            let now = ctx.input(|i| i.time);
            match (v.as_str(), running) {
                ("running", Some(s)) if s < 3.0 => self.frame_no = self.frame_no.min(90),
                ("cancel", Some(s)) if s >= 1.5 => {
                    if let Some(i) = self.tabs.iter().position(|t| t.running) {
                        self.cancel_run(ctx, i, CancelWhy::User);
                    }
                    self.frame_no = self.frame_no.min(90);
                }
                ("timeout" | "cancel", Some(_)) if now < 25.0 => self.frame_no = self.frame_no.min(90),
                _ => {}
            }
        }
        if self.frame_no >= 120 && !self.shot_requested {
            self.shot_requested = true;
            let done = self.shot_done.clone();
            let c2 = ctx.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                let [w, h] = img.size;
                let mut bytes = Vec::with_capacity(w * h * 4);
                for px in &img.pixels {
                    bytes.extend_from_slice(&px.to_srgba_unmultiplied());
                }
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, bytes) {
                    if let Err(e) = buf.save(&path) {
                        eprintln!("screenshot: {e}");
                    }
                }
                done.store(true, Ordering::SeqCst);
                c2.request_repaint();
            })));
        }
    }
}
