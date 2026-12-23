use super::*;
use super::palette::Cmd;
use crate::i18n::tr;

/// Editor SQL > Apri editor SQL / Nuovo script SQL: what each one does.
const OPEN_TIP: &str = tn!("Passa all'editor già aperto per la connessione selezionata; se non c'è, riapre il suo ultimo script salvato; solo se non ne ha ne crea uno nuovo");
/// Esegui istruzione / Esegui script / Formatta outside an editor.
const NOT_EDITOR: &str = tn!("Disponibile in un editor SQL");
const NEW_TIP: &str = tn!("Crea sempre uno script nuovo e vuoto per la connessione selezionata (F3 invece riprende quello già aperto o l'ultimo salvato)");

impl App {
    pub(super) fn shortcuts(&mut self, ctx: &egui::Context) {
        let sc = |m: Modifiers, k: Key| KeyboardShortcut::new(m, k);
        // COMMAND = Ctrl on Windows and Linux, Cmd on macOS
        let ctrl_shift = Modifiers::COMMAND | Modifiers::SHIFT;
        if ctx.input_mut(|i| i.consume_shortcut(&sc(ctrl_shift, Key::N))) {
            self.wizard = Some(Wizard::new());
        }
        if self.wizard.is_some() {
            return;
        }
        // Ctrl+P (Cmd+P): the command palette; while it is open the other shortcuts wait
        if ctx.input_mut(|i| i.consume_shortcut(&sc(Modifiers::COMMAND, Key::P))) && (self.palette.is_some() || self.window_free()) {
            self.toggle_palette(ctx);
        }
        if self.palette.is_some() {
            return;
        }
        // Delete on the navigator (nothing being typed, no window open): asks to delete the
        // selected connection, or drop the selected object
        if self.tree_active && self.window_free() && ctx.memory(|m| m.focused().is_none()) && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Delete)) {
            self.delete_selected();
        }
        if ctx.input_mut(|i| i.consume_shortcut(&sc(Modifiers::COMMAND, Key::CloseBracket))) {
            self.open_script(None);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&sc(Modifiers::NONE, Key::F3))) {
            self.open_editor(None);
        }
        // only in an editor: elsewhere the keys stay with what has the focus (e.g. a document's editor)
        if self.editor_in_front() && ctx.input_mut(|i| i.consume_shortcut(&sc(Modifiers::COMMAND, Key::Enter))) {
            self.run_tab(ctx, self.active_tab, false);
        }
        if self.editor_in_front() && ctx.input_mut(|i| i.consume_shortcut(&sc(Modifiers::ALT, Key::X))) {
            self.run_tab(ctx, self.active_tab, true);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&sc(Modifiers::COMMAND, Key::S))) && !self.tabs.is_empty() {
            if self.tabs[self.active_tab].grid.docs.edit.is_some() {
                // a MongoDB document is open in the editor: Ctrl+S saves it
                self.tabs[self.active_tab].grid.docs.save_now = true;
            } else if matches!(self.tabs[self.active_tab].kind, TabKind::Data { .. }) {
                self.save_edits(ctx, self.active_tab);
            } else if matches!(self.tabs[self.active_tab].kind, TabKind::Structure { .. }) {
                // the table editor: its changes, in the preview
                let ok = self.tabs[self.active_tab].dirty && self.tabs[self.active_tab].conn.and_then(|c| self.conn(c)).is_some_and(|c| !c.read_only);
                if ok && self.window_free() {
                    self.editor_save(self.active_tab);
                }
            } else {
                self.save_tab(ctx, self.active_tab, false);
            }
        }
        if ctx.input_mut(|i| i.consume_shortcut(&sc(Modifiers::COMMAND, Key::W))) && !self.tabs.is_empty() {
            self.tabs.remove(self.active_tab);
            self.active_tab = self.active_tab.saturating_sub(1);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&sc(Modifiers::NONE, Key::F5))) {
            if let Some((c, p)) = self.selected.clone() {
                self.refresh_node(ctx, c, p);
            }
        }
        if self.can_format() && self.window_free() && ctx.input_mut(|i| i.consume_shortcut(&sc(ctrl_shift, Key::F))) {
            self.format_active(ctx);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&sc(ctrl_shift, Key::D))) {
            self.focus_filter = true;
        }
        if ctx.input_mut(|i| i.consume_shortcut(&sc(ctrl_shift, Key::H))) {
            self.show_history();
        }
        // F2: rename the selected connection (when nothing is being typed)
        if ctx.memory(|m| m.focused().is_none()) && ctx.input_mut(|i| i.consume_shortcut(&sc(Modifiers::NONE, Key::F2))) {
            if let Some((c, path)) = self.selected.clone() {
                if path.is_empty() {
                    if let Some(name) = self.conn(c).map(|x| x.name.clone()) {
                        self.rename = Some((c, name));
                    }
                }
            }
        }
        // Ctrl+Z / Ctrl+Y on a table: undo / redo grid edits (text fields keep their own undo)
        let no_focus = ctx.memory(|m| m.focused().is_none());
        if no_focus && !self.tabs.is_empty() && matches!(self.tabs[self.active_tab].kind, TabKind::Data { .. }) {
            let undo = ctx.input_mut(|i| i.consume_shortcut(&sc(Modifiers::COMMAND, Key::Z)));
            let redo = ctx.input_mut(|i| i.consume_shortcut(&sc(Modifiers::COMMAND, Key::Y)) || i.consume_shortcut(&sc(ctrl_shift, Key::Z)));
            if undo || redo {
                self.undo_tab(self.active_tab, redo);
            }
        }
    }

    /// Opens the record a foreign-key cell points to: the linked table, filtered on that value.
    pub(super) fn follow_link(&mut self, ctx: &egui::Context, idx: usize, col: &str, val: &str) {
        let Some(t) = self.tabs.get(idx) else { return };
        let (Some(conn), TabKind::Data { path }) = (t.conn, t.kind.clone()) else { return };
        let Some(Ok(m)) = &t.meta else { return };
        let Some(fk) = m.fks.iter().find(|f| f.column == col).cloned() else { return };
        let from_id = t.id;
        let kind = self.conn(conn).map(|c| c.kind).unwrap_or_default();
        let mut target = path.clone();
        if let Some(last) = target.last_mut() {
            *last = Seg::new(NodeKind::Table, fk.ref_table.clone());
        }
        let filter = format!("{} = {}", db::quote_ident(kind, &fk.ref_column), db::sql_literal(kind, &Some(val.to_string())));
        let existing = self.tabs.iter().position(|t| t.conn == Some(conn) && matches!(&t.kind, TabKind::Data { path: q } if *q == target));
        let i = match existing {
            Some(i) => {
                if !self.tabs[i].edits.is_empty() {
                    self.active_tab = i;
                    self.toast(ctx, theme::kbd(&tf!("{tabella} ha modifiche non salvate: salvale (Ctrl+S) o annullale prima di seguire il collegamento", tabella = fk.ref_table)), false);
                    return;
                }
                i
            }
            None => {
                let i = self.new_tab(fk.ref_table.clone(), Some(conn), TabKind::Data { path: target.clone() }, String::new());
                let id = self.tabs[i].id;
                self.send(ctx, conn, Job::Meta { tab: id, path: target.clone() });
                i
            }
        };
        let t = &mut self.tabs[i];
        t.filter = filter;
        t.sub = DataView::Data;
        t.follow_col = Some(fk.ref_column.clone());
        t.came_from = Some(from_id);
        self.active_tab = i;
        self.reload_tab(ctx, i);
    }

    pub(super) fn menu_bar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let weak = self.p.weak;
        // one menu entry: label and shortcut from the action, off (with the reason) when it can't be
        // used; `tip` is marked with tn! and translated here
        let cmd = |app: &mut App, ui: &mut Ui, c: Cmd, tip: Option<&'static str>| {
            let (_, label, sc) = c.info();
            let off = app.cmd_off(c);
            let b = egui::Button::new(label).shortcut_text(RichText::new(theme::kbd(sc)).color(weak));
            let mut r = ui.add_enabled(off.is_none(), b);
            if let Some(t) = tip {
                r = r.on_hover_text(theme::kbd(tr(t)));
            }
            if let Some(off) = &off {
                r = r.on_disabled_hover_text(off.why);
            }
            if r.clicked() {
                app.run_cmd(&ctx, c);
            }
        };
        let sel_conn = self.selected.as_ref().map(|s| s.0);
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button(t!("File"), |ui| {
                cmd(self, ui, Cmd::NewScript, Some(NEW_TIP));
                cmd(self, ui, Cmd::OpenFile, None);
                ui.separator();
                cmd(self, ui, Cmd::Save, None);
                cmd(self, ui, Cmd::SaveAs, None);
                cmd(self, ui, Cmd::CloseTab, None);
                cmd(self, ui, Cmd::CloseAll, Some(tn!("Chiude tutte le schede e cancella le schede salvate per il prossimo avvio")));
                ui.separator();
                cmd(self, ui, Cmd::ExportCsv, None);
                ui.separator();
                cmd(self, ui, Cmd::ExportConns, None);
                cmd(self, ui, Cmd::ImportConns, None);
                cmd(self, ui, Cmd::ImportDbeaver, None);
                cmd(self, ui, Cmd::Refresh, None);
                ui.separator();
                cmd(self, ui, Cmd::Quit, None);
            });
            ui.menu_button(t!("Modifica"), |ui| {
                cmd(self, ui, Cmd::CopyValue, None);
                cmd(self, ui, Cmd::EditConn, None);
                cmd(self, ui, Cmd::DeleteConn, None);
                ui.separator();
                cmd(self, ui, Cmd::Uuid, None);
            });
            ui.menu_button(t!("Naviga"), |ui| {
                if ui.add(egui::Button::new(t!("Palette comandi…")).shortcut_text(RichText::new(theme::kbd("Ctrl+P")).color(weak))).on_hover_text(t!("Cerca connessioni, tabelle, script, snippet e azioni dei menu")).clicked() {
                    self.toggle_palette(&ctx);
                    ui.close();
                }
                cmd(self, ui, Cmd::OpenObject, None);
                cmd(self, ui, Cmd::NextTab, None);
            });
            ui.menu_button(t!("Cerca"), |ui| {
                cmd(self, ui, Cmd::SearchMeta, None);
                cmd(self, ui, Cmd::SearchResults, None);
            });
            ui.menu_button(t!("Editor SQL"), |ui| {
                cmd(self, ui, Cmd::OpenEditor, Some(OPEN_TIP));
                if ui.add(egui::Button::new(t!("Nuovo script SQL")).shortcut_text(RichText::new(theme::kbd("Ctrl+]")).color(weak))).on_hover_text(theme::kbd(tr(NEW_TIP))).clicked() {
                    self.run_cmd(&ctx, Cmd::NewScript);
                }
                ui.separator();
                cmd(self, ui, Cmd::RunStatement, None);
                cmd(self, ui, Cmd::RunScript, None);
                ui.separator();
                cmd(self, ui, Cmd::Format, Some(tn!("Formatta la selezione, o tutto l'editor se non c'è selezione (Ctrl+Z annulla). Per MongoDB riordina il JSON di comandi e documenti.")));
            });
            ui.menu_button(t!("Database"), |ui| {
                cmd(self, ui, Cmd::NewConn, None);
                cmd(self, ui, Cmd::Drivers, None);
                ui.separator();
                cmd(self, ui, Cmd::Connect, None);
                cmd(self, ui, Cmd::Reconnect, None);
                cmd(self, ui, Cmd::Disconnect, None);
                cmd(self, ui, Cmd::DisconnectAll, None);
                ui.separator();
                if let Some(c) = sel_conn {
                    let mut ro = self.conn(c).map(|c| c.read_only).unwrap_or(false);
                    if ui.checkbox(&mut ro, t!("Sola lettura")).changed() {
                        self.run_cmd(&ctx, Cmd::ToggleReadOnly);
                    }
                }
            });
            ui.menu_button(t!("Finestra"), |ui| {
                ui.checkbox(&mut self.show_left, t!("Connessioni"));
                ui.checkbox(&mut self.show_files, t!("Script"));
                ui.checkbox(&mut self.show_right, t!("Pannello laterale"));
                if ui.button(t!("Snippet")).on_hover_text(t!("Crea, modifica, cerca ed elimina gli snippet")).clicked() {
                    self.run_cmd(&ctx, Cmd::Snippets);
                    ui.close();
                }
                cmd(self, ui, Cmd::History, Some(tn!("Le query eseguite: cerca, filtra, riapri o esegui di nuovo")));
                ui.separator();
                ui.menu_button(t!("Aspetto"), |ui| {
                    for (mode, label) in THEMES {
                        if ui.radio(self.store.theme == *mode, tr(label)).clicked() {
                            self.set_theme(&ctx, mode);
                            ui.close();
                        }
                    }
                });
                cmd(self, ui, Cmd::ResetLayout, None);
                ui.separator();
                cmd(self, ui, Cmd::Prefs, None);
            });
            ui.menu_button(t!("Aiuto"), |ui| {
                cmd(self, ui, Cmd::CheckUpdates, None);
                cmd(self, ui, Cmd::Diagnostics, None);
                cmd(self, ui, Cmd::LogFolder, None);
                cmd(self, ui, Cmd::About, None);
                cmd(self, ui, Cmd::SampleDb, None);
                cmd(self, ui, Cmd::ClearHistory, None);
            });
        });
    }

    /// Files from the command line (also those of a later start, see `instance.rs`): a script
    /// in an editor (the tab already showing it, if any), a .dbnova file in the import window.
    pub(super) fn open_paths(&mut self, ctx: &egui::Context, files: Vec<PathBuf>) {
        for p in files {
            let dbnova = p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("dbnova"));
            crate::applog::write(&format!("Apro il file ricevuto all'avvio ({})", if dbnova { "connessioni .dbnova" } else { "script" }));
            if dbnova {
                self.import_conn_path(ctx, p);
            } else if let Some(i) = self.tabs.iter().position(|t| t.file.as_ref().is_some_and(|f| crate::platform::same_file(f, &p))) {
                self.active_tab = i;
            } else if p.is_file() {
                self.open_file(p);
            } else {
                self.toast(ctx, t!("Il file non si può aprire"), false);
                self.value_view = Some((t!("Apri file").into(), tf!("Il file non esiste o non si può leggere:\n{file}", file = p.display())));
            }
        }
    }

    /// A later start asked for this window: un-minimized and in front.
    pub(super) fn raise_window(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        #[cfg(target_os = "windows")]
        if crate::instance::raise_window(frame) {
            return;
        }
        let _ = frame;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    pub(super) fn open_file(&mut self, p: PathBuf) {
        self.open_file_for(p, None);
    }

    /// Opens a script file in a new editor, for `conn` (None: the selected connection).
    pub(super) fn open_file_for(&mut self, p: PathBuf, conn: Option<u64>) {
        if let Ok(text) = std::fs::read_to_string(&p) {
            let conn = conn.or_else(|| self.selected.as_ref().map(|s| s.0)).or_else(|| self.store.connections.first().map(|c| c.id));
            let title = p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
            let idx = self.new_tab(title, conn, TabKind::Script, text);
            self.tabs[idx].file = Some(p);
        }
    }

    /// "it", "en" or "auto" (follow the system): everything changes at the next frame.
    pub(super) fn set_language(&mut self, ctx: &egui::Context, language: &str) {
        self.store.language = language.to_string();
        crate::i18n::set(crate::i18n::of_setting_here(language));
        for t in &mut self.tabs {
            if let TabKind::Structure { path } = &t.kind {
                // a new table: still the path of its folder
                t.title = structure::tab_title(path.last().filter(|s| s.kind == NodeKind::Table).map(|s| s.name.as_str()));
            }
        }
        self.store.save();
        ctx.request_repaint();
    }

    /// "chiaro", "scuro" or "auto" (follow the system).
    pub(super) fn set_theme(&mut self, ctx: &egui::Context, mode: &str) {
        self.store.theme = mode.to_string();
        ctx.set_theme(theme::preference(mode));
        self.follow_theme(ctx);
        self.store.save();
    }

    /// Every frame: the palette follows the theme egui shows (with "auto", the system's, also
    /// when it changes while the app is open). When the system doesn't say, dark is used.
    pub(super) fn follow_theme(&mut self, ctx: &egui::Context) {
        let dark = ctx.theme() == egui::Theme::Dark;
        if dark != self.p.dark {
            self.p = theme::palette(dark);
            self.store.dark = dark;
        }
        if self.store.theme == "auto" && ctx.system_theme().is_none() && !self.theme_fallback_logged && self.frame_seen > 10 {
            self.theme_fallback_logged = true;
            crate::applog::write("Tema: il sistema non indica se è chiaro o scuro, uso il tema scuro");
        }
        self.frame_seen += 1;
    }

    pub(super) fn toolbar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let p = self.p;
        let sel = self.selected.as_ref().map(|s| s.0);
        let st = sel.map(|c| self.state(c)).unwrap_or(ConnState::Disconnected);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if icons::tool_button(ui, Icon::Plus, t!("Nuova connessione"), t!("Nuova connessione (Ctrl+Maiusc+N)"), &p, true).clicked() {
                self.wizard = Some(Wizard::new());
            }
            sep(ui, &p);
            if icons::tool_button(ui, Icon::Plug, "", t!("Connetti"), &p, sel.is_some() && st != ConnState::Connected).clicked() {
                if let Some(c) = sel {
                    self.toggle_expand(&ctx, c, vec![], Some(true));
                }
            }
            if icons::tool_button(ui, Icon::Refresh, "", t!("Invalida/Riconnetti"), &p, st == ConnState::Connected).clicked() {
                if let Some(c) = sel {
                    self.reconnect(&ctx, c);
                }
            }
            if icons::tool_button(ui, Icon::Unplug, "", t!("Disconnetti"), &p, st == ConnState::Connected).clicked() {
                if let Some(c) = sel {
                    self.disconnect(c);
                }
            }
            sep(ui, &p);
            let tip = t!("Apri editor SQL / Mongo (F3): l'editor già aperto per la connessione selezionata, o il suo ultimo script salvato. Per uno script nuovo: Ctrl+]");
            if icons::tool_button(ui, Icon::Script, "SQL", tip, &p, !self.store.connections.is_empty()).clicked() {
                self.open_editor(None);
            }
            let has_tab = !self.tabs.is_empty();
            let editor = self.editor_in_front();
            let tip = |t: &'static str| if editor { t } else { tr(NOT_EDITOR) };
            if icons::tool_button(ui, Icon::Play, t!("Esegui"), tip(t!("Esegui istruzione (Ctrl+Invio)")), &p, editor).clicked() {
                self.run_tab(&ctx, self.active_tab, false);
            }
            if icons::tool_button(ui, Icon::PlayAll, "", tip(t!("Esegui script (Alt+X)")), &p, editor).clicked() {
                self.run_tab(&ctx, self.active_tab, true);
            }
            if icons::tool_button(ui, Icon::Save, "", t!("Salva script (Ctrl+S)"), &p, has_tab).clicked() {
                self.save_tab(&ctx, self.active_tab, false);
            }
            if icons::tool_button(ui, Icon::Export, "", t!("Esporta risultati in CSV"), &p, has_tab).clicked() {
                self.export_tab(&ctx, self.active_tab);
            }
            sep(ui, &p);
            // "Struttura": the structure items of the selected table / view / collection
            let target = self.selected.clone().filter(|(_, path)| path.last().is_some_and(|s| matches!(s.kind, NodeKind::Table | NodeKind::View | NodeKind::Collection)));
            let r = icons::tool_button(ui, Icon::Column, t!("Struttura"), t!("Modifica, rinomina, duplica, svuota o elimina l'oggetto selezionato"), &p, target.is_some());
            if let Some((conn, path)) = target {
                let kind = self.conn(conn).map(|c| c.kind).unwrap_or_default();
                egui::Popup::menu(&r).show(|ui| {
                    self.structure_items(ui, &ctx, conn, kind, &path);
                    if path.last().is_some_and(|s| s.kind != NodeKind::Index) && ui.button(t!("Apri dati")).clicked() {
                        self.open_data(&ctx, conn, path.clone());
                        ui.close();
                    }
                });
            }
            sep(ui, &p);
            let ro = sel.and_then(|c| self.conn(c)).map(|c| c.read_only).unwrap_or(false);
            if icons::tool_button(ui, Icon::Lock, if ro { t!("Sola lettura") } else { "" }, t!("Sola lettura on/off"), &p, sel.is_some()).clicked() {
                if let Some(c) = sel {
                    if let Some(cfg) = self.store.connections.iter_mut().find(|x| x.id == c) {
                        cfg.read_only = !cfg.read_only;
                    }
                    self.store.save();
                    self.reconnect(&ctx, c);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let dark = p.dark;
                let tip = if self.store.theme == "auto" { t!("Tema chiaro/scuro (ora segue il sistema; Automatico si sceglie nelle Preferenze)") } else { t!("Tema chiaro/scuro (Automatico si sceglie nelle Preferenze)") };
                if icons::tool_button(ui, if dark { Icon::Sun } else { Icon::Moon }, "", tip, &p, true).clicked() {
                    self.set_theme(&ctx, if dark { "chiaro" } else { "scuro" });
                }
                if icons::tool_button(ui, Icon::Gear, "", t!("Preferenze"), &p, true).clicked() {
                    self.prefs_open = true;
                }
                if icons::tool_button(ui, Icon::Search, "", t!("Filtra le connessioni (Ctrl+Maiusc+D)"), &p, true).clicked() {
                    self.focus_filter = true;
                    self.show_left = true;
                }
            });
        });
    }

    pub(super) fn status_bar(&mut self, ui: &mut Ui) {
        let p = self.p;
        ui.horizontal(|ui| {
            // the selected connection, else the one of the tab in front
            let sel = self.selected.as_ref().map(|s| s.0).or_else(|| self.tabs.get(self.active_tab).and_then(|t| t.conn));
            match sel.and_then(|c| self.conn(c)) {
                Some(c) => {
                    // the state's dot only when connected (green) or failed / lost (red)
                    if let Some(col) = state_dot(&p, self.state(c.id)) {
                        ui.label(RichText::new("●").color(col).small());
                    }
                    ui.label(RichText::new(tf!("Connessione: {nome}", nome = c.name)).small().color(p.text));
                    if self.state(c.id) == ConnState::Lost {
                        ui.label(RichText::new(t!("· Connessione persa: il server non risponde")).small().color(p.err));
                    } else if self.live.get(&c.id).is_some_and(|l| l.plain && l.state == ConnState::Connected) {
                        ui.label(RichText::new(t!("· in chiaro (senza cifratura)")).small().color(p.folder));
                    }
                    if let Some((ec, text)) = env_badge(c) {
                        badge(ui, ec, &text).on_hover_text(c.environment_name().map(|e| tf!("Ambiente: {nome}", nome = e)).unwrap_or_else(|| t!("Ambiente personalizzato").into()));
                    }
                    if c.read_only {
                        ui.label(RichText::new(t!("sola lettura")).small().color(p.weak));
                    }
                    if let Some(l) = self.live.get(&c.id) {
                        if !l.version.is_empty() {
                            ui.label(RichText::new(format!("· {}", l.version)).small().color(p.weak));
                        }
                    }
                }
                None => {
                    ui.label(RichText::new(t!("Nessuna connessione selezionata")).small().color(p.weak));
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(crate::i18n::lang().code()).small().color(p.weak));
                ui.separator();
                ui.label(RichText::new(chrono::Local::now().format("UTC%:z").to_string()).small().color(p.weak));
                ui.separator();
                if let Some(t) = self.tabs.get(self.active_tab) {
                    if let Some(rs) = t.results.get(t.active_result) {
                        let text = match rs.rows.len() {
                            1 => tf!("1 riga · {ms} ms", ms = t.last_ms),
                            n => tf!("{righe} righe · {ms} ms", righe = n, ms = t.last_ms),
                        };
                        ui.label(RichText::new(text).small().color(p.weak));
                    }
                }
            });
        });
    }
}
