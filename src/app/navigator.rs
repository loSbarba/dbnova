use super::*;

struct RowResp {
    response: egui::Response,
    toggled: bool,
}

#[allow(clippy::too_many_arguments)]
fn tree_row(ui: &mut Ui, p: &Palette, depth: usize, expandable: bool, expanded: bool, icon: Icon, label: &str, detail: &str, selected: bool) -> RowResp {
    let h = 24.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    if selected {
        ui.painter().rect_filled(rect.shrink2(vec2(2.0, 0.0)), CornerRadius::same(6), p.accent_soft);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect.shrink2(vec2(2.0, 0.0)), CornerRadius::same(6), p.hover);
    }
    let x0 = rect.left() + 6.0 + depth as f32 * 16.0;
    let chevron = egui::Rect::from_min_size(egui::pos2(x0, rect.top() + 4.0), Vec2::splat(16.0));
    let mut toggled = false;
    if expandable {
        let cresp = ui.interact(chevron, resp.id.with("chev"), Sense::click());
        toggled = cresp.clicked();
        let c = chevron.center();
        let col = if cresp.hovered() { p.text } else { p.weak };
        let pts = if expanded {
            vec![c + vec2(-4.0, -2.0), c + vec2(4.0, -2.0), c + vec2(0.0, 3.0)]
        } else {
            vec![c + vec2(-2.0, -4.0), c + vec2(3.0, 0.0), c + vec2(-2.0, 4.0)]
        };
        ui.painter().add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
    }
    let icon_rect = egui::Rect::from_min_size(egui::pos2(x0 + 18.0, rect.top() + 4.0), Vec2::splat(16.0));
    icons::paint(ui.painter(), icon_rect, icon, p);
    let resp = row_text(ui, p, resp, rect, x0 + 40.0, label, FontId::proportional(13.5), detail);
    RowResp { response: resp, toggled }
}

/// A row of a flat list (the "Script" panel): icon and name, no room for an arrow.
fn list_row(ui: &mut Ui, p: &Palette, icon: Icon, label: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect.shrink2(vec2(2.0, 0.0)), CornerRadius::same(6), p.hover);
    }
    let icon_rect = egui::Rect::from_min_size(egui::pos2(rect.left() + 8.0, rect.top() + 4.0), Vec2::splat(16.0));
    icons::paint(ui.painter(), icon_rect, icon, p);
    row_text(ui, p, resp, rect, rect.left() + 30.0, label, FontId::proportional(13.5), "")
}

/// A tree row's name and its grey detail, kept inside the row: the name first (cut with "…"
/// when needed), the detail in what's left. The whole text shows on hover when anything is cut.
#[allow(clippy::too_many_arguments)]
fn row_text(ui: &Ui, p: &Palette, resp: egui::Response, rect: egui::Rect, x: f32, label: &str, font: FontId, detail: &str) -> egui::Response {
    let avail = rect.right() - 8.0 - x;
    let name = crate::fit::fit(ui.painter(), label, font, p.text, avail, 1, false);
    let (tw, gh) = (name.galley.size().x, name.galley.size().y);
    ui.painter().galley(egui::pos2(x, rect.center().y - gh / 2.0), name.galley, p.text);
    let mut cut = name.cut;
    if !detail.is_empty() {
        let rest = avail - tw - 8.0;
        if rest > 28.0 {
            let d = crate::fit::fit(ui.painter(), detail, FontId::proportional(12.0), p.weak, rest, 1, false);
            let dh = d.galley.size().y;
            ui.painter().galley(egui::pos2(x + tw + 8.0, rect.center().y - dh / 2.0), d.galley, p.weak);
            cut |= d.cut;
        } else {
            cut = true;
        }
    }
    if cut {
        let full = if detail.is_empty() { label.to_string() } else { format!("{label}\n{detail}") };
        resp.on_hover_text(full)
    } else {
        resp
    }
}

/// A folder of the connection tree: arrow, folder icon, name and how many connections it holds.
/// It can be dragged, and things dragged onto it go inside.
fn folder_row(ui: &mut Ui, p: &Palette, depth: usize, open: bool, name: &str, count: &str) -> RowResp {
    let h = 26.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click_and_drag());
    let target = resp.dnd_hover_payload::<Drag>().is_some();
    if target {
        ui.painter().rect_filled(rect.shrink2(vec2(2.0, 0.0)), CornerRadius::same(7), p.accent_soft);
        ui.painter().rect_stroke(rect.shrink2(vec2(2.0, 0.0)), CornerRadius::same(7), Stroke::new(1.0, p.accent), StrokeKind::Inside);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect.shrink2(vec2(2.0, 0.0)), CornerRadius::same(7), p.hover);
    }
    let x0 = rect.left() + 6.0 + depth as f32 * 16.0;
    let chevron = egui::Rect::from_min_size(egui::pos2(x0, rect.top() + 5.0), Vec2::splat(16.0));
    let cresp = ui.interact(chevron, resp.id.with("chev"), Sense::click());
    let c = chevron.center();
    let pts = if open {
        vec![c + vec2(-4.0, -2.0), c + vec2(4.0, -2.0), c + vec2(0.0, 3.0)]
    } else {
        vec![c + vec2(-2.0, -4.0), c + vec2(3.0, 0.0), c + vec2(-2.0, 4.0)]
    };
    ui.painter().add(egui::Shape::convex_polygon(pts, if cresp.hovered() { p.text } else { p.weak }, Stroke::NONE));
    let icon_rect = egui::Rect::from_min_size(egui::pos2(x0 + 20.0, rect.top() + 5.0), Vec2::splat(16.0));
    icons::paint(ui.painter(), icon_rect, Icon::Folder, p);
    let resp = row_text(ui, p, resp, rect, x0 + 42.0, name, semibold(13.5), count);
    RowResp { response: resp, toggled: cresp.clicked() }
}

#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_arguments)]
fn conn_row(ui: &mut Ui, p: &Palette, indent: f32, expanded: bool, driver: &model::DriverInfo, name: &str, detail: &str, selected: bool, st: ConnState, env: Option<(Color32, String)>, warn: Option<&str>) -> RowResp {
    let h = 28.0;
    // click_and_drag: still a click when the pointer doesn't move, a drag into a folder when it does
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click_and_drag());
    if selected {
        ui.painter().rect_filled(rect.shrink2(vec2(2.0, 0.0)), CornerRadius::same(7), p.accent_soft);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect.shrink2(vec2(2.0, 0.0)), CornerRadius::same(7), p.hover);
    }
    let x0 = rect.left() + 6.0 + indent;
    let chevron = egui::Rect::from_min_size(egui::pos2(x0, rect.top() + 6.0), Vec2::splat(16.0));
    let cresp = ui.interact(chevron, resp.id.with("chev"), Sense::click());
    let c = chevron.center();
    let pts = if expanded {
        vec![c + vec2(-4.0, -2.0), c + vec2(4.0, -2.0), c + vec2(0.0, 3.0)]
    } else {
        vec![c + vec2(-2.0, -4.0), c + vec2(3.0, 0.0), c + vec2(-2.0, 4.0)]
    };
    ui.painter().add(egui::Shape::convex_polygon(pts, if cresp.hovered() { p.text } else { p.weak }, Stroke::NONE));
    let b = egui::Rect::from_min_size(egui::pos2(x0 + 18.0, rect.top() + 4.0), Vec2::splat(20.0));
    crate::logos::db_icon(ui.painter(), b, driver, p, false);
    // the dot on the logo is the connection's state only: green connected, red failed or lost,
    // none otherwise
    if let Some(col) = state_dot(p, st) {
        ui.painter().circle_filled(b.right_bottom() - vec2(1.0, 1.0), 4.5, p.surface);
        ui.painter().circle_filled(b.right_bottom() - vec2(1.0, 1.0), 3.3, col);
    }
    // the environment: a thin stripe just before the arrow (so inside a folder it stays at the
    // row's indent, within the hierarchy), and its label after the name
    if let Some((col, _)) = &env {
        let stripe = egui::Rect::from_min_max(egui::pos2(x0 - 4.0, rect.top() + 3.0), egui::pos2(x0 - 1.0, rect.bottom() - 3.0));
        ui.painter().rect_filled(stripe, CornerRadius::same(2), *col);
    }
    let x = x0 + 46.0;
    // a warning at the end of the row (unverified certificates, a connection in clear)
    let mut text_rect = rect;
    if let Some(tip) = warn {
        text_rect.max.x -= 20.0;
        let w = egui::Rect::from_center_size(egui::pos2(rect.right() - 14.0, rect.center().y), Vec2::splat(16.0));
        ui.painter().text(w.center(), egui::Align2::CENTER_CENTER, "⚠", FontId::proportional(13.0), p.folder);
        ui.interact(w, resp.id.with("warn"), Sense::hover()).on_hover_text(tip);
    }
    let resp = match &env {
        None => row_text(ui, p, resp, text_rect, x, name, semibold(13.5), detail),
        Some((col, label)) => {
            // name (cut if needed), the label right after it, then the address in what is left
            let pill = pill_galley(ui, label);
            let pill_w = pill.size().x + 12.0;
            let avail = text_rect.right() - 8.0 - x;
            let fitted = crate::fit::fit(ui.painter(), name, semibold(13.5), p.text, (avail - pill_w - 6.0).max(30.0), 1, false);
            let (tw, gh) = (fitted.galley.size().x, fitted.galley.size().y);
            let mut cut = fitted.cut;
            ui.painter().galley(egui::pos2(x, rect.center().y - gh / 2.0), fitted.galley, p.text);
            let pr = egui::Rect::from_min_size(egui::pos2(x + tw + 6.0, rect.center().y - 8.0), vec2(pill_w, 16.0));
            paint_pill(ui.painter(), pr, *col, pill);
            let rest = text_rect.right() - 8.0 - (pr.right() + 8.0);
            if !detail.is_empty() {
                if rest > 28.0 {
                    let d = crate::fit::fit(ui.painter(), detail, FontId::proportional(12.0), p.weak, rest, 1, false);
                    let dh = d.galley.size().y;
                    ui.painter().galley(egui::pos2(pr.right() + 8.0, rect.center().y - dh / 2.0), d.galley, p.weak);
                    cut |= d.cut;
                } else {
                    cut = true;
                }
            }
            if cut {
                let full = if detail.is_empty() { name.to_string() } else { format!("{name}\n{detail}") };
                resp.on_hover_text(full)
            } else {
                resp
            }
        }
    };
    RowResp { response: resp, toggled: cresp.clicked() }
}

impl App {
    pub(super) fn toggle_expand(&mut self, ctx: &egui::Context, conn: u64, path: Vec<Seg>, force: Option<bool>) {
        let key = (conn, path_key(&path));
        let node = self.tree.entry(key).or_default();
        node.path = path.clone();
        node.expanded = force.unwrap_or(!node.expanded);
        if node.expanded && node.children.is_none() && !node.loading {
            node.loading = true;
            node.error = None;
            self.send(ctx, conn, Job::Children { path });
        }
    }

    pub(super) fn refresh_node(&mut self, ctx: &egui::Context, conn: u64, path: Vec<Seg>) {
        let prefix = path_key(&path);
        self.tree.retain(|(c, k), _| !(*c == conn && k.starts_with(&prefix) && k.len() > prefix.len()));
        let n = self.tree.entry((conn, prefix)).or_default();
        n.path = path.clone();
        n.children = None;
        n.loading = false;
        let root = path.is_empty();
        self.toggle_expand(ctx, conn, path, Some(true));
        if root {
            self.send(ctx, conn, Job::Names);
        }
    }

    pub(super) fn select(&mut self, ctx: &egui::Context, conn: u64, path: Vec<Seg>) {
        self.selected = Some((conn, path.clone()));
        let describable = path.last().map(|s| matches!(s.kind, NodeKind::Table | NodeKind::View | NodeKind::Collection)).unwrap_or(false);
        if describable && self.state(conn) == ConnState::Connected {
            self.details = Some((conn, path.clone(), Ok(vec![])));
            self.send(ctx, conn, Job::Describe { path });
        } else if path.is_empty() {
            self.details = None;
        }
    }

    pub(super) fn open_create_db(&mut self, conn: u64, kind: DriverKind, refresh: Vec<Seg>, in_db: Option<String>) {
        if self.conn(conn).map(|c| c.read_only).unwrap_or(false) {
            return;
        }
        self.create_db = Some(CreateDb {
            conn,
            kind,
            refresh,
            in_db,
            name: String::new(),
            charset: "utf8mb4".into(),
            collation: String::new(),
            owner: String::new(),
            encoding: String::new(),
            collection: t!("dati").into(),
        });
    }

    pub(super) fn delete_connection(&mut self, id: u64) {
        self.disconnect(id);
        if let Err(e) = crate::secrets::delete(id) {
            crate::applog::write(&format!("Password della connessione eliminata non tolta da {}: {e}", crate::secrets::backend_label()));
        }
        if let Err(e) = crate::secrets::delete_ssh(id) {
            crate::applog::write(&format!("Password SSH della connessione eliminata non tolta da {}: {e}", crate::secrets::backend_label()));
        }
        self.store.forget_unsaved(id);
        self.store.connections.retain(|c| c.id != id);
        for t in &mut self.tabs {
            if t.conn == Some(id) {
                t.conn = None;
            }
        }
        if self.selected.as_ref().map(|s| s.0) == Some(id) {
            self.selected = None;
        }
        self.store.save();
    }

    pub(super) fn left_panel(&mut self, ui: &mut Ui) {
        let p = self.p;
        if self.show_files {
            // about a quarter of the column at first (the connections get the rest), so a small
            // window still shows a good part of the tree; it can be dragged taller
            let start = (ui.available_height() * 0.25).clamp(130.0, 210.0);
            egui::Panel::bottom("files-panel")
                .resizable(true)
                .default_size(start)
                .min_size(120.0)
                .show_separator_line(false)
                .frame(egui::Frame::new().inner_margin(Margin { left: 0, right: 0, top: 8, bottom: 0 }))
                .show(ui, |ui| {
                    card(ui, &p, |ui| self.files_card(ui));
                });
        }
        egui::CentralPanel::no_frame().show(ui, |ui| {
            card(ui, &p, |ui| self.navigator(ui));
        });
    }

    /// The "Script" panel: the saved scripts (double click opens one), "Nuovo script" and the
    /// scripts folder in its title, and the dashboard of the selected connection at the bottom.
    fn files_card(&mut self, ui: &mut Ui) {
        let p = self.p;
        let ctx = ui.ctx().clone();
        let mut new_script = false;
        let mut open_folder = false;
        let mut reload = false;
        panel_header(ui, &p, &[t!("Script")], 0, |ui| {
            new_script = icons::tool_button(ui, Icon::Plus, "", &theme::kbd(t!("Nuovo script (Ctrl+])")), &p, true).clicked();
            open_folder = icons::tool_button(ui, Icon::Folder, "", t!("Apri la cartella degli script"), &p, true).clicked();
            reload = icons::tool_button(ui, Icon::Refresh, "", t!("Aggiorna l'elenco"), &p, true).clicked();
        });
        if new_script {
            self.open_script(None);
        }
        if open_folder {
            if let Err(e) = crate::platform::open(&model::scripts_dir().to_string_lossy()) {
                self.toast(&ctx, e, false);
            }
        }
        if reload {
            self.refresh_scripts();
        }
        // the dashboard row stays at the bottom, the scripts scroll above it
        let target = self.dashboard_target();
        egui::Panel::bottom("files-dashboard").show_separator_line(false).frame(egui::Frame::new()).show(ui, |ui| {
            ui.add(egui::Separator::default().spacing(4.0));
            let tip = match target {
                Some(c) => tf!("Apre la dashboard di «{nome}»: grafici dal vivo di sessioni, transazioni e I/O", nome = self.conn(c).map(|c| c.name.as_str()).unwrap_or("")),
                None => t!("Seleziona una connessione a MySQL, PostgreSQL, SQL Server o MongoDB").to_string(),
            };
            let r = list_row(ui, &p, Icon::Dashboard, "Dashboard").on_hover_text(tip);
            if r.clicked() {
                if let Some(c) = target {
                    self.open_dashboard(&ctx, c);
                }
            }
            ui.add_space(2.0);
        });
        // the list in the room left above the dashboard row (it scrolls when that is short)
        egui::CentralPanel::no_frame().show(ui, |ui| egui::ScrollArea::vertical().id_salt("files").auto_shrink(false).show(ui, |ui| {
            if self.scripts.is_empty() {
                ui.add_space(14.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(t!("Nessuno script salvato")).color(p.weak));
                    ui.label(RichText::new(theme::kbd(t!("Gli script salvati con Ctrl+S compaiono qui."))).small().color(p.weak));
                });
            }
            for s in self.scripts.clone() {
                let name = s.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                let r = list_row(ui, &p, Icon::Script, &name).on_hover_text(t!("Doppio clic per aprirlo"));
                if r.double_clicked() {
                    self.open_file(s.clone());
                }
                r.context_menu(|ui| {
                    if ui.button(t!("Apri")).clicked() {
                        self.open_file(s.clone());
                        ui.close();
                    }
                    if ui.button(t!("Elimina file")).clicked() {
                        if model::look_only() {
                            self.toast(&ctx, crate::i18n::tr(LOOK_ONLY_FILES), false);
                        } else {
                            let _ = std::fs::remove_file(&s);
                            self.refresh_scripts();
                        }
                        ui.close();
                    }
                });
            }
        }));
    }

    /// The connection "Dashboard" opens: the selected one if it has a dashboard, else the first
    /// connection that has one.
    fn dashboard_target(&self) -> Option<u64> {
        let has = |c: &ConnectionConfig| db::stats_sql(c.kind).is_some() || c.kind.is_mongo();
        let sel = self.selected.as_ref().map(|s| s.0).and_then(|id| self.conn(id)).filter(|c| has(c)).map(|c| c.id);
        sel.or_else(|| self.store.connections.iter().find(|c| has(c)).map(|c| c.id))
    }

    pub(super) fn navigator(&mut self, ui: &mut Ui) {
        let p = self.p;
        let ctx = ui.ctx().clone();
        let mut new_conn = false;
        let mut new_folder = false;
        panel_header(ui, &p, &[t!("Connessioni")], 0, |ui| {
            if icons::tool_button(ui, Icon::Plus, "", t!("Nuova connessione"), &p, true).clicked() {
                new_conn = true;
            }
            if icons::tool_button(ui, Icon::Folder, "", t!("Nuova cartella"), &p, true).clicked() {
                new_folder = true;
            }
        });
        if new_folder {
            self.folder_edit = Some((None, None, String::new()));
        }
        if new_conn {
            self.wizard = Some(Wizard::new());
        }
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            let r = ui.add(egui::TextEdit::singleline(&mut self.filter).hint_text(t!("Filtra le connessioni per nome")).desired_width(ui.available_width() - 8.0));
            if self.focus_filter {
                r.request_focus();
                self.focus_filter = false;
            }
        });
        ui.add_space(4.0);
        let empty = self.store.connections.is_empty() && self.store.folders.is_empty();
        let (show_f, show_c) = self.store.filtered(&self.filter);
        let filtering = !self.filter.trim().is_empty();
        let mut moves: Vec<(Drag, Option<u64>)> = Vec::new();
        egui::ScrollArea::vertical().id_salt("nav").auto_shrink(false).show(ui, |ui| {
            if empty {
                ui.add_space(20.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(t!("Nessuna connessione")).color(p.weak));
                    if ui.button(t!("Nuova connessione")).clicked() {
                        self.wizard = Some(Wizard::new());
                    }
                });
            }
            self.tree_level(ui, &ctx, None, 0, &show_f, &show_c, filtering, &mut moves);
            if filtering && show_c.is_empty() && show_f.is_empty() && !empty {
                ui.add_space(12.0);
                ui.vertical_centered(|ui| ui.label(RichText::new(t!("Nessuna connessione trovata")).color(p.weak)));
            }
            // the empty space below: dropping here moves back to the main level
            let rest = ui.available_size().max(vec2(ui.available_width(), 40.0));
            let (rect, resp) = ui.allocate_exact_size(rest, Sense::hover());
            if let Some(d) = resp.dnd_hover_payload::<Drag>() {
                let _ = d;
                ui.painter().rect_stroke(rect.shrink(4.0), CornerRadius::same(8), Stroke::new(1.0, p.accent), StrokeKind::Inside);
                ui.painter().text(rect.center_top() + vec2(0.0, 18.0), egui::Align2::CENTER_CENTER, t!("Livello principale"), FontId::proportional(12.0), p.accent);
            }
            if let Some(d) = resp.dnd_release_payload::<Drag>() {
                moves.push((*d, None));
            }
        });
        // what is being dragged follows the pointer
        if let (Some(d), Some(pos)) = (egui::DragAndDrop::payload::<Drag>(&ctx), ctx.pointer_latest_pos()) {
            let label = match *d {
                Drag::Conn(id) => self.conn(id).map(|c| c.name.clone()).unwrap_or_default(),
                Drag::Folder(id) => self.store.folder(id).map(|f| tf!("Cartella {nome}", nome = f.name)).unwrap_or_default(),
            };
            egui::Area::new(egui::Id::new("drag-label")).order(egui::Order::Tooltip).fixed_pos(pos + vec2(14.0, 6.0)).interactable(false).show(&ctx, |ui| {
                egui::Frame::new().fill(p.surface).stroke(Stroke::new(1.0, p.accent)).corner_radius(CornerRadius::same(6)).inner_margin(Margin::symmetric(8, 4)).show(ui, |ui| {
                    ui.label(RichText::new(label).color(p.text));
                });
            });
        }
        if !moves.is_empty() {
            for (d, to) in moves {
                self.move_item(&ctx, d, to);
            }
        }
    }

    /// Moves a connection or a folder (drag and drop, "Sposta in cartella").
    fn move_item(&mut self, ctx: &egui::Context, d: Drag, to: Option<u64>) {
        let moved = match d {
            Drag::Conn(id) => self.store.move_connection(id, to),
            Drag::Folder(id) => {
                let ok = self.store.move_folder(id, to);
                if !ok && to.is_some_and(|t| self.store.folder_within(t, id)) {
                    self.toast(ctx, t!("Una cartella non può andare dentro sé stessa"), false);
                }
                ok
            }
        };
        if moved {
            if let Some(t) = to {
                if let Some(f) = self.store.folders.iter_mut().find(|f| f.id == t) {
                    f.open = true;
                }
            }
            self.store.save();
        }
    }

    /// One level of the connection tree: its folders, then its connections (alphabetical).
    #[allow(clippy::too_many_arguments)]
    fn tree_level(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        parent: Option<u64>,
        depth: usize,
        show_f: &std::collections::HashSet<u64>,
        show_c: &std::collections::HashSet<u64>,
        filtering: bool,
        moves: &mut Vec<(Drag, Option<u64>)>,
    ) {
        let p = self.p;
        let (folders, conns) = self.store.folder_items(parent);
        for f in folders.into_iter().filter(|f| show_f.contains(&f.id)) {
            // while filtering, folders with a match open by themselves (their saved state stays)
            let open = f.open || filtering;
            let count = self.store.connections.iter().filter(|c| c.folder == Some(f.id)).count();
            let r = folder_row(ui, &p, depth, open, &f.name, &count.to_string());
            if r.toggled || r.response.double_clicked() {
                if let Some(x) = self.store.folders.iter_mut().find(|x| x.id == f.id) {
                    x.open = !open;
                }
                self.store.save();
            }
            r.response.dnd_set_drag_payload(Drag::Folder(f.id));
            if let Some(d) = r.response.dnd_release_payload::<Drag>() {
                moves.push((*d, Some(f.id)));
            }
            let fid = f.id;
            r.response.context_menu(|ui| {
                if ui.button(t!("Nuova connessione qui…")).clicked() {
                    let mut w = Wizard::new();
                    w.folder = Some(fid);
                    self.wizard = Some(w);
                    ui.close();
                }
                if ui.button(t!("Nuova cartella qui…")).clicked() {
                    self.folder_edit = Some((None, Some(fid), String::new()));
                    ui.close();
                }
                if ui.button(t!("Rinomina…")).clicked() {
                    self.folder_edit = Some((Some(fid), None, f.name.clone()));
                    ui.close();
                }
                self.move_menu(ui, ctx, Drag::Folder(fid), parent);
                if ui.button(t!("Esporta cartella…")).on_hover_text(t!("Salva le connessioni di questa cartella in un file .dbnova")).clicked() {
                    self.conn_export = Some(ConnExport::new(self.store.connections_in(fid)));
                    ui.close();
                }
                ui.separator();
                if ui.button(RichText::new(t!("Elimina cartella…")).color(p.err)).clicked() {
                    self.folder_delete = Some(fid);
                    ui.close();
                }
            });
            if open {
                self.tree_level(ui, ctx, Some(f.id), depth + 1, show_f, show_c, filtering, moves);
            }
        }
        for c in conns.into_iter().filter(|c| show_c.contains(&c.id)) {
            self.connection_row(ui, ctx, &c, depth, moves);
        }
    }

    /// "Sposta in cartella ▸": the main level and every folder (not the item itself or inside it).
    fn move_menu(&mut self, ui: &mut Ui, ctx: &egui::Context, d: Drag, current: Option<u64>) {
        let mut targets: Vec<(Option<u64>, String)> = vec![(None, t!("Livello principale").into())];
        let mut fs: Vec<(Option<u64>, String)> = self
            .store
            .folders
            .iter()
            .filter(|f| match d {
                Drag::Folder(me) => !self.store.folder_within(f.id, me),
                Drag::Conn(_) => true,
            })
            .map(|f| (Some(f.id), self.store.folder_path(f.id)))
            .collect();
        fs.sort_by_key(|x| x.1.to_lowercase());
        targets.extend(fs);
        ui.menu_button(t!("Sposta in cartella"), |ui| {
            for (t, label) in targets {
                if ui.add_enabled(t != current, egui::Button::new(label)).clicked() {
                    self.move_item(ctx, d, t);
                    ui.close();
                }
            }
            ui.separator();
            if ui.button(t!("Nuova cartella…")).clicked() {
                self.folder_edit = Some((None, None, String::new()));
                ui.close();
            }
        });
    }

    fn connection_row(&mut self, ui: &mut Ui, ctx: &egui::Context, c: &ConnectionConfig, depth: usize, moves: &mut Vec<(Drag, Option<u64>)>) {
        let p = self.p;
        let id = c.id;
        let key = (id, String::new());
        let expanded = self.tree.get(&key).map(|n| n.expanded).unwrap_or(false);
        let st = self.state(id);
        let selected = self.selected.as_ref().map(|(sc, sp)| *sc == id && sp.is_empty()).unwrap_or(false);
        let d = c.driver();
        let plain = self.live.get(&id).is_some_and(|l| l.plain && l.state == ConnState::Connected);
        let warn = if c.insecure_tls() {
            Some(t!("Accetta qualsiasi certificato: la connessione non è verificata (chi intercetta la rete può fingersi il server). Si cambia nella scheda Avanzate."))
        } else if plain {
            Some(t!("Connessa senza cifratura: il server non ha accettato TLS (SSL «Se disponibile»)"))
        } else {
            None
        };
        let r = conn_row(ui, &p, depth as f32 * 16.0, expanded, d, &c.name, &c.display_detail(), selected, st, env_badge(c), warn);
        if selected && self.reveal {
            self.reveal = false;
            r.response.scroll_to_me(Some(Align::Center));
        }
        if let Some(e) = c.environment_name() {
            r.response.clone().on_hover_text(if c.read_only { tf!("Ambiente: {ambiente} · sola lettura", ambiente = e) } else { tf!("Ambiente: {ambiente}", ambiente = e) });
        }
        // drag it into a folder; something dropped on it goes into the same folder
        r.response.dnd_set_drag_payload(Drag::Conn(id));
        if r.response.dnd_hover_payload::<Drag>().is_some_and(|x| *x != Drag::Conn(id)) {
            ui.painter().rect_stroke(r.response.rect.shrink2(vec2(2.0, 0.0)), CornerRadius::same(7), Stroke::new(1.0, p.accent), StrokeKind::Inside);
        }
        if let Some(x) = r.response.dnd_release_payload::<Drag>() {
            if *x != Drag::Conn(id) {
                moves.push((*x, c.folder));
            }
        }
        if r.toggled {
            self.toggle_expand(ctx, id, vec![], None);
        }
        if r.response.clicked() {
            self.select(ctx, id, vec![]);
            self.tree_active = true;
        }
        if r.response.double_clicked() {
            self.toggle_expand(ctx, id, vec![], None);
        }
        r.response.context_menu(|ui| {
            if st != ConnState::Connected && ui.button(t!("Connetti")).clicked() {
                self.toggle_expand(ctx, id, vec![], Some(true));
                ui.close();
            }
            if st == ConnState::Connected {
                if ui.button(t!("Invalida/Riconnetti")).clicked() {
                    self.reconnect(ctx, id);
                    ui.close();
                }
                if ui.button(t!("Disconnetti")).clicked() {
                    self.disconnect(id);
                    ui.close();
                }
            }
            ui.separator();
            if ui.button(t!("Editor SQL")).clicked() {
                self.open_script(Some(id));
                ui.close();
            }
            let server = matches!(c.kind, DriverKind::MySql | DriverKind::Postgres | DriverKind::SqlServer | DriverKind::MongoDb);
            if server && ui.add_enabled(!c.read_only, egui::Button::new(t!("Crea nuovo database…"))).clicked() {
                let refresh = if c.kind == DriverKind::MongoDb { vec![] } else { vec![Seg::new(NodeKind::Folder, "databases")] };
                self.open_create_db(id, c.kind, refresh, None);
                ui.close();
            }
            if server && ui.button("Dashboard").on_hover_text(t!("Grafici dal vivo: sessioni, transazioni, I/O")).clicked() {
                self.open_dashboard(ctx, id);
                ui.close();
            }
            if ui.button(t!("Aggiorna")).clicked() {
                self.refresh_node(ctx, id, vec![]);
                ui.close();
            }
            if c.kind.is_file() {
                let base = std::path::Path::new(&c.file_path).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "database".into());
                self.export_menu(ui, ctx, id, &[], c.kind, true, &base);
                self.sql_import_menu(ui, ctx, id, c.kind, vec![Seg::new(NodeKind::Folder, "tables")], &base, None);
            }
            ui.separator();
            if ui.button(t!("Modifica connessione…")).clicked() {
                self.fill_password(id);
                let c = self.conn(id).cloned().unwrap_or_else(|| c.clone());
                self.wizard = Some(Wizard::edit(c));
                ui.close();
            }
            if ui.add(egui::Button::new(t!("Rinomina…")).shortcut_text("F2")).clicked() {
                self.rename = Some((id, c.name.clone()));
                ui.close();
            }
            if ui.button(t!("Copia informazioni")).on_hover_text(t!("Nome, tipo e indirizzo (senza password)")).clicked() {
                let info = format!("{}\n{}\n{}", c.name, c.driver().title(), c.url_preview());
                ui.ctx().copy_text(info);
                ui.close();
            }
            self.move_menu(ui, ctx, Drag::Conn(id), c.folder);
            if ui.button(t!("Duplica")).clicked() {
                // the copy gets its own entry in the password store
                self.fill_password(id);
                let mut copy = self.conn(id).cloned().unwrap_or_else(|| c.clone());
                copy.id = self.store.next_id;
                self.store.next_id += 1;
                copy.name = tf!("{nome} (copia)", nome = c.name);
                copy.sample = false;
                self.store_password(&copy);
                self.store.connections.push(copy);
                self.store.save();
                ui.close();
            }
            if ui.button(t!("Esporta…")).on_hover_text(t!("Salva questa connessione in un file .dbnova")).clicked() {
                self.conn_export = Some(ConnExport::new([id]));
                ui.close();
            }
            if ui.button(t!("Elimina")).clicked() {
                self.confirm_delete = Some(id);
                ui.close();
            }
        });
        if expanded {
            self.children_rows(ui, ctx, id, vec![], 1 + depth, c.kind);
        }
    }

    /// "Esporta dati" (one table / collection) or "Esporta tutto" (every table of a database,
    /// one file each into a folder), in the formats that suit the database.
    #[allow(clippy::too_many_arguments)]
    fn export_menu(&mut self, ui: &mut Ui, ctx: &egui::Context, conn: u64, path: &[Seg], kind: DriverKind, all: bool, name: &str) {
        let label = if all { t!("Esporta tutto…") } else { t!("Esporta dati…") };
        ui.menu_button(label, |ui| {
            let formats: &[db::ExportFormat] = if kind == DriverKind::MongoDb {
                &[db::ExportFormat::Json, db::ExportFormat::JsonLines, db::ExportFormat::Csv]
            } else {
                &[db::ExportFormat::Csv, db::ExportFormat::Json, db::ExportFormat::SqlInserts]
            };
            for &f in formats {
                if ui.button(f.label()).clicked() {
                    ui.close();
                    // a name from the server: never "." / ".." (the folder above), see safe_file_name
                    let safe = db::export::safe_file_name(name);
                    let dest = if all {
                        match rfd::FileDialog::new().set_title(t!("Cartella in cui salvare i file")).pick_folder().map(|d| db::export::file_in(&d, &safe)) {
                            Some(Ok(d)) => Some(d),
                            Some(Err(e)) => {
                                self.toast(ctx, e, false);
                                None
                            }
                            None => None,
                        }
                    } else {
                        rfd::FileDialog::new().add_filter(f.label(), &[f.ext()]).set_file_name(format!("{safe}.{}", f.ext())).save_file()
                    };
                    if let Some(dest) = dest {
                        self.toast(ctx, tf!("Esportazione di {nome} in corso…", nome = name), true);
                        self.send(ctx, conn, Job::Export { path: path.to_vec(), format: f, dest, all });
                    }
                }
            }
        });
    }

    /// Asks for a file and opens the import dialog. `new_coll`: MongoDB, import into a new
    /// collection of the database at `path` (named after the file).
    pub(super) fn start_import(&mut self, ctx: &egui::Context, conn: u64, path: Vec<Seg>, kind: DriverKind, target: &str, new_coll: bool) {
        if self.conn(conn).map(|c| c.read_only).unwrap_or(false) {
            self.toast(ctx, t!("Connessione in sola lettura: non si può importare"), false);
            return;
        }
        let file = rfd::FileDialog::new()
            .set_title(tf!("File da importare in {nome}", nome = target))
            .add_filter("CSV, JSON, JSON Lines", &["csv", "tsv", "txt", "json", "jsonl", "ndjson"])
            .add_filter(t!("Tutti i file"), &["*"])
            .pick_file();
        let Some(file) = file else { return };
        self.open_import(conn, path, kind, target, new_coll, file);
    }

    /// SQL databases, schemas and "Tabelle" folders: import a file as a new table, or open a
    /// .sql file (a dump, a script) ready to run. `tables` is the "tables" folder the new table
    /// goes in; `db` the database to switch to in the script (MySQL / SQL Server).
    fn sql_import_menu(&mut self, ui: &mut Ui, ctx: &egui::Context, conn: u64, kind: DriverKind, tables: Vec<Seg>, target: &str, db: Option<&str>) {
        if matches!(kind, DriverKind::MongoDb | DriverKind::Csv) {
            return;
        }
        let ro = self.conn(conn).map(|c| c.read_only).unwrap_or(false);
        if ui.add_enabled(!ro, egui::Button::new(t!("Importa in una nuova tabella…"))).on_hover_text(t!("Crea una tabella da un file CSV, JSON o JSON Lines")).clicked() {
            ui.close();
            self.start_import(ctx, conn, tables, kind, target, true);
            return;
        }
        if ui.button(t!("Apri file SQL…")).on_hover_text(theme::kbd(t!("Apre uno script o un dump .sql pronto da eseguire (Esegui script, Alt+X)"))).clicked() {
            ui.close();
            if let Some(file) = rfd::FileDialog::new().set_title(t!("Script SQL da aprire")).add_filter("SQL", &["sql", "txt"]).add_filter(t!("Tutti i file"), &["*"]).pick_file() {
                match std::fs::read(&file) {
                    Ok(bytes) => {
                        let text = String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}').to_string();
                        let prefix = match (kind, db) {
                            (DriverKind::MySql | DriverKind::SqlServer, Some(d)) => format!("USE {};\n\n", db::quote_ident(kind, d)),
                            _ => String::new(),
                        };
                        let title = file.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| "script.sql".into());
                        self.new_tab(title, Some(conn), TabKind::Script, format!("{prefix}{text}"));
                        self.toast(ctx, theme::kbd(t!("Script aperto: premi «Esegui script» (Alt+X) per eseguirlo tutto")), true);
                    }
                    Err(e) => self.toast(ctx, format!("{}: {e}", file.display()), false),
                }
            }
        }
    }

    pub(super) fn open_import(&mut self, conn: u64, path: Vec<Seg>, kind: DriverKind, target: &str, new_coll: bool, file: PathBuf) {
        let format = db::import::ImportFormat::from_path(&file).unwrap_or(db::import::ImportFormat::Csv);
        let mut stem = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| t!("importati").into());
        if kind != DriverKind::MongoDb {
            // a table name that needs no quotes: letters, digits and _
            stem = stem.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
        }
        let mut d = ImportDlg {
            conn,
            kind,
            path,
            target: target.to_string(),
            file,
            format,
            empty_null: true,
            data: Err(String::new()),
            new_coll: new_coll.then_some(stem),
        };
        d.reload();
        self.import = Some(d);
    }

    fn children_rows(&mut self, ui: &mut Ui, ctx: &egui::Context, conn: u64, path: Vec<Seg>, depth: usize, kind: DriverKind) {
        let p = self.p;
        let key = (conn, path_key(&path));
        let (loading, children, error) = match self.tree.get(&key) {
            Some(n) => (n.loading, n.children.clone(), n.error.clone()),
            None => (false, None, None),
        };
        if loading {
            ui.horizontal(|ui| {
                ui.add_space(depth as f32 * 16.0 + 24.0);
                ui.spinner();
                ui.label(RichText::new(t!("caricamento…")).color(p.weak));
            });
            return;
        }
        if let Some(e) = &error {
            // only the error: no "(vuoto)" under it, as if there were no tables
            ui.horizontal(|ui| {
                ui.add_space(depth as f32 * 16.0 + 24.0);
                ui.vertical(|ui| {
                    let (msg, details) = db::split_details(e);
                    ui.add(egui::Label::new(RichText::new(format!("⚠ {msg}")).color(p.err)).wrap());
                    if let Some(d) = details {
                        egui::CollapsingHeader::new(RichText::new(t!("Dettagli")).small().color(p.weak)).id_salt(("tree-err", conn, path_key(&path))).show(ui, |ui| {
                            ui.add(egui::Label::new(RichText::new(d).monospace().size(11.0).color(p.weak)).wrap().selectable(true));
                            if ui.small_button(t!("Copia")).clicked() {
                                ui.ctx().copy_text(d.to_string());
                            }
                        });
                    }
                });
            });
            return;
        }
        let Some(children) = children else { return };
        if children.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(depth as f32 * 16.0 + 24.0);
                ui.label(RichText::new(t!("(vuoto)")).color(p.weak).italics());
            });
        }
        for ch in children {
            let mut cpath = path.clone();
            cpath.push(ch.seg.clone());
            let ckey = (conn, path_key(&cpath));
            let expanded = self.tree.get(&ckey).map(|n| n.expanded).unwrap_or(false);
            let selected = self.selected.as_ref().map(|(c, sp)| *c == conn && *sp == cpath).unwrap_or(false);
            let icon = match ch.seg.kind {
                NodeKind::Folder => Icon::Folder,
                NodeKind::Table => Icon::Table,
                NodeKind::View => Icon::View,
                NodeKind::Column => Icon::Column,
                NodeKind::Index => Icon::Index,
                NodeKind::Trigger => Icon::Trigger,
                NodeKind::Sequence => Icon::Sequence,
                NodeKind::Collection => Icon::Collection,
                NodeKind::Schema => Icon::Schema,
                NodeKind::Database => Icon::Database,
                NodeKind::Info => Icon::Info,
            };
            let r = tree_row(ui, &p, depth, !ch.leaf, expanded, icon, &ch.label.text(), &ch.detail.text(), selected);
            if selected && self.reveal {
                self.reveal = false;
                r.response.scroll_to_me(Some(Align::Center));
            }
            let openable = matches!(ch.seg.kind, NodeKind::Table | NodeKind::View | NodeKind::Collection);
            if r.toggled {
                self.toggle_expand(ctx, conn, cpath.clone(), None);
            }
            if r.response.clicked() || r.response.secondary_clicked() {
                self.select(ctx, conn, cpath.clone());
                self.tree_active = true;
            }
            // test aid: this node's menu opens by itself (screenshots)
            if self.demo_menu.as_ref() == Some(&cpath) && self.frame_no > 40 {
                self.demo_menu = None;
                self.demo_click = Some((r.response.rect.left_center() + vec2(70.0, 0.0), 0));
            }
            if r.response.double_clicked() {
                if openable {
                    self.open_data(ctx, conn, cpath.clone());
                } else if !ch.leaf {
                    self.toggle_expand(ctx, conn, cpath.clone(), None);
                } else if let Some((title, sql)) = (ch.seg.kind == NodeKind::Info).then(|| db::info_sql(kind, &ch.seg.name)).flatten() {
                    // Amministrazione / Informazioni di sistema: open the query and run it
                    let i = self.new_tab(title.to_string(), Some(conn), TabKind::Script, sql.to_string());
                    self.run_tab(ctx, i, true);
                }
            }
            r.response.context_menu(|ui| {
                if openable && ui.button(t!("Apri dati")).clicked() {
                    self.open_data(ctx, conn, cpath.clone());
                    ui.close();
                }
                if openable && ch.seg.kind != NodeKind::Table && ui.button(t!("Genera query di lettura")).clicked() {
                    let text = generate_select(kind, &cpath);
                    self.new_tab(format!("{} – query", ch.label.text()), Some(conn), TabKind::Script, text);
                    ui.close();
                }
                if openable {
                    ui.separator();
                }
                // structure: new / change / rename / duplicate / empty / drop (0.7.0)
                self.structure_items(ui, ctx, conn, kind, &cpath);
                let ro = self.conn(conn).map(|c| c.read_only).unwrap_or(false);
                // the "Database" folder: create a new one
                if ch.seg.kind == NodeKind::Folder && ch.seg.name == "databases" {
                    if ui.add_enabled(!ro, egui::Button::new(t!("Crea nuovo database…"))).clicked() {
                        self.open_create_db(conn, kind, cpath.clone(), None);
                        ui.close();
                    }
                    ui.separator();
                }
                // the "Utenti" folder and the users in it: create / drop a user
                let users_folder = ch.seg.kind == NodeKind::Folder && ch.seg.name == "users";
                let in_users = path.last().map(|s| s.kind == NodeKind::Folder && s.name == "users").unwrap_or(false) && ch.seg.kind == NodeKind::Info;
                if (users_folder || in_users) && kind != DriverKind::MongoDb {
                    let refresh = if users_folder { cpath.clone() } else { path.clone() };
                    if ui.add_enabled(!ro, egui::Button::new(t!("Crea nuovo utente…"))).clicked() {
                        self.create_user = Some(CreateUser {
                            conn,
                            kind,
                            refresh: refresh.clone(),
                            name: String::new(),
                            password: String::new(),
                            host: "%".into(),
                            create_db: false,
                        });
                        ui.close();
                    }
                    if users_folder && ui.button(t!("Visualizza privilegi degli utenti")).clicked() {
                        if let Some((title, sql)) = db::info_sql(kind, "privileges") {
                            let i = self.new_tab(title.to_string(), Some(conn), TabKind::Script, sql.to_string());
                            self.run_tab(ctx, i, true);
                        }
                        ui.close();
                    }
                    if in_users && ui.add_enabled(!ro, egui::Button::new(RichText::new(t!("Elimina utente…")).color(self.p.err))).clicked() {
                        let n = ch.seg.name.clone();
                        let sql = db::drop_user_sql(kind, &n);
                        self.drop_obj = Some(DropObj { conn, what: "user", name: n, sql, refresh, typed: String::new() });
                        ui.close();
                    }
                    ui.separator();
                }
                if ch.seg.kind == NodeKind::Database {
                    let d = ch.seg.name.clone();
                    if ui.button(t!("Editor SQL su questo database")).clicked() {
                        let text = match kind {
                            DriverKind::MySql => format!("USE {};\n\n", db::quote_ident(kind, &d)),
                            DriverKind::SqlServer => format!("USE {};\n\n", db::quote_ident(kind, &d)),
                            DriverKind::MongoDb => format!("use {d}\n\n"),
                            _ => format!("-- database {d}\n"),
                        };
                        self.new_tab(format!("<{d}> Script"), Some(conn), TabKind::Script, text);
                        ui.close();
                    }
                    if kind == DriverKind::MongoDb
                        && ui.add_enabled(!ro, egui::Button::new(t!("Importa in una nuova raccolta…"))).on_hover_text(t!("Da un file CSV, JSON o JSON Lines (mongoexport)")).clicked()
                    {
                        ui.close();
                        self.start_import(ctx, conn, cpath.clone(), kind, &d, true);
                    }
                    ui.separator();
                }
                if openable {
                    self.export_menu(ui, ctx, conn, &cpath, kind, false, &ch.seg.name);
                }
                if matches!(ch.seg.kind, NodeKind::Table | NodeKind::Collection)
                    && ui.add_enabled(!ro, egui::Button::new(t!("Importa dati…"))).on_hover_text(t!("Aggiungi righe da un file CSV, JSON o JSON Lines")).clicked()
                {
                    ui.close();
                    self.start_import(ctx, conn, cpath.clone(), kind, &ch.seg.name, false);
                }
                let group = matches!(ch.seg.kind, NodeKind::Database | NodeKind::Schema) || (ch.seg.kind == NodeKind::Folder && ch.seg.name == "tables");
                if group {
                    let name = if ch.seg.kind == NodeKind::Folder { path.last().map(|s| s.name.clone()).unwrap_or_else(|| t!("tabelle").into()) } else { ch.seg.name.clone() };
                    self.export_menu(ui, ctx, conn, &cpath, kind, true, &name);
                    // SQL: a file as a new table (in the database's default schema), or a .sql script
                    let mut tables = cpath.clone();
                    match (ch.seg.kind, kind) {
                        (NodeKind::Database, DriverKind::Postgres) => tables.push(Seg::new(NodeKind::Schema, "public")),
                        (NodeKind::Database, DriverKind::SqlServer) => tables.push(Seg::new(NodeKind::Schema, "dbo")),
                        _ => {}
                    }
                    if ch.seg.kind != NodeKind::Folder {
                        tables.push(Seg::new(NodeKind::Folder, "tables"));
                    }
                    let db_name = cpath.iter().rev().find(|s| s.kind == NodeKind::Database).map(|s| s.name.clone());
                    self.sql_import_menu(ui, ctx, conn, kind, tables, &name, db_name.as_deref());
                }
                if openable || group {
                    ui.separator();
                }
                if ui.button(t!("Copia nome")).clicked() {
                    ui.ctx().copy_text(ch.seg.name.clone());
                    ui.close();
                }
                if !ch.leaf && ui.button(t!("Aggiorna")).clicked() {
                    self.refresh_node(ctx, conn, cpath.clone());
                    ui.close();
                }
            });
            if expanded && !ch.leaf {
                self.children_rows(ui, ctx, conn, cpath, depth + 1, kind);
            }
        }
    }
}
