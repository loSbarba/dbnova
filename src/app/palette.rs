//! Palette comandi (Ctrl+P, Cmd+P on macOS): one search box for connections, databases,
//! schemas, tables, views, collections, saved scripts, snippets and every menu action.

use super::*;
use crate::i18n::tr;
use std::collections::HashSet;

/// Every action of the menus (and the structure / data actions on the selected object), so the
/// menus and the palette do exactly the same thing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Cmd {
    NewScript,
    OpenFile,
    Save,
    SaveAs,
    CloseTab,
    CloseAll,
    ExportCsv,
    ExportConns,
    ImportConns,
    ImportDbeaver,
    Refresh,
    Quit,
    CopyValue,
    EditConn,
    DeleteConn,
    Uuid,
    OpenObject,
    NextTab,
    SearchMeta,
    SearchResults,
    OpenEditor,
    RunStatement,
    RunScript,
    Format,
    NewConn,
    Drivers,
    Connect,
    Reconnect,
    Disconnect,
    DisconnectAll,
    ToggleReadOnly,
    ShowConnections,
    ShowFiles,
    ShowSide,
    Snippets,
    History,
    ThemeLight,
    ThemeDark,
    ThemeAuto,
    ResetLayout,
    Prefs,
    CheckUpdates,
    Diagnostics,
    LogFolder,
    About,
    SampleDb,
    ClearHistory,
    // on the object selected in the navigator / the tab in front
    CreateDb,
    NewTable,
    NewView,
    EditStructure,
    RenameTable,
    TruncateTable,
    DropTable,
    ImportData,
    SaveEdits,
}

use Cmd::*;

/// In the order the menus show them.
const ALL: &[Cmd] = &[
    NewScript, OpenFile, Save, SaveAs, CloseTab, CloseAll, ExportCsv, ExportConns, ImportConns, ImportDbeaver, Refresh, Quit, CopyValue, EditConn, DeleteConn, Uuid, OpenObject, NextTab,
    SearchMeta, SearchResults, OpenEditor, RunStatement, RunScript, Format, NewConn, Drivers, Connect, Reconnect, Disconnect, DisconnectAll, ToggleReadOnly, ShowConnections, ShowFiles,
    ShowSide, Snippets, History, ThemeLight, ThemeDark, ThemeAuto, ResetLayout, Prefs, CheckUpdates, Diagnostics, LogFolder, About, SampleDb, ClearHistory, CreateDb, NewTable, NewView,
    EditStructure, RenameTable, TruncateTable, DropTable, ImportData, SaveEdits,
];

impl Cmd {
    /// (menu, label, shortcut as written in the menus: theme::kbd turns Ctrl into Cmd on macOS)
    pub(super) fn info(self) -> (&'static str, &'static str, &'static str) {
        let (menu, label, keys) = match self {
            NewScript => (tn!("File"), tn!("Nuovo script"), "Ctrl+]"),
            OpenFile => (tn!("File"), tn!("Apri file…"), "Ctrl+O"),
            Save => (tn!("File"), tn!("Salva"), "Ctrl+S"),
            SaveAs => (tn!("File"), tn!("Salva con nome…"), ""),
            CloseTab => (tn!("File"), tn!("Chiudi"), "Ctrl+W"),
            CloseAll => (tn!("File"), tn!("Chiudi tutte le schede"), ""),
            ExportCsv => (tn!("File"), tn!("Esporta risultati in CSV…"), ""),
            ExportConns => (tn!("File"), tn!("Esporta connessioni…"), ""),
            ImportConns => (tn!("File"), tn!("Importa connessioni…"), ""),
            ImportDbeaver => (tn!("File"), tn!("Importa da DBeaver…"), ""),
            Refresh => (tn!("File"), tn!("Aggiorna"), "F5"),
            Quit => (tn!("File"), tn!("Esci"), ""),
            CopyValue => (tn!("Modifica"), tn!("Copia valore selezionato"), ""),
            EditConn => (tn!("Modifica"), tn!("Modifica connessione…"), ""),
            DeleteConn => (tn!("Modifica"), tn!("Cancella connessione"), "Elimina"), // i18n:ok, theme::kbd
            Uuid => (tn!("Modifica"), tn!("Genera UUID"), ""),
            OpenObject => (tn!("Naviga"), tn!("Apri oggetto database…"), "Ctrl+Maiusc+D"),
            NextTab => (tn!("Naviga"), tn!("Scheda successiva"), ""),
            SearchMeta => (tn!("Cerca"), tn!("DB Metadata (filtra connessioni)"), ""),
            SearchResults => (tn!("Cerca"), tn!("Nei risultati…"), ""),
            OpenEditor => (tn!("Editor SQL"), tn!("Apri editor SQL"), "F3"),
            RunStatement => (tn!("Editor SQL"), tn!("Esegui istruzione"), "Ctrl+Invio"),
            RunScript => (tn!("Editor SQL"), tn!("Esegui script"), "Alt+X"),
            Format => (tn!("Editor SQL"), tn!("Formatta"), "Ctrl+Maiusc+F"),
            NewConn => (tn!("Database"), tn!("Nuova connessione"), "Ctrl+Maiusc+N"),
            Drivers => (tn!("Database"), tn!("Gestore driver"), ""),
            Connect => (tn!("Database"), tn!("Connetti"), ""),
            Reconnect => (tn!("Database"), tn!("Invalida/Riconnetti"), ""),
            Disconnect => (tn!("Database"), tn!("Disconnetti"), ""),
            DisconnectAll => (tn!("Database"), tn!("Disconnetti tutto"), ""),
            ToggleReadOnly => (tn!("Database"), tn!("Sola lettura (attiva o disattiva)"), ""),
            ShowConnections => (tn!("Finestra"), tn!("Mostra o nascondi Connessioni"), ""),
            ShowFiles => (tn!("Finestra"), tn!("Mostra o nascondi Script"), ""),
            ShowSide => (tn!("Finestra"), tn!("Mostra o nascondi Pannello laterale"), ""),
            Snippets => (tn!("Finestra"), tn!("Snippet"), ""),
            History => (tn!("Finestra"), tn!("Cronologia"), "Ctrl+Maiusc+H"),
            ThemeLight => (tn!("Finestra › Aspetto"), tn!("Tema chiaro"), ""),
            ThemeDark => (tn!("Finestra › Aspetto"), tn!("Tema scuro"), ""),
            ThemeAuto => (tn!("Finestra › Aspetto"), tn!("Tema automatico (segui il sistema)"), ""),
            ResetLayout => (tn!("Finestra"), tn!("Reimposta la prospettiva"), ""),
            Prefs => (tn!("Finestra"), tn!("Preferenze"), ""),
            CheckUpdates => (tn!("Aiuto"), tn!("Cerca aggiornamenti"), ""),
            Diagnostics => (tn!("Aiuto"), tn!("Copia diagnostica"), ""),
            LogFolder => (tn!("Aiuto"), tn!("Apri cartella log"), ""),
            About => (tn!("Aiuto"), tn!("Informazioni"), ""),
            SampleDb => (tn!("Aiuto"), tn!("Crea database di esempio"), ""),
            ClearHistory => (tn!("Aiuto"), tn!("Svuota cronologia…"), ""),
            CreateDb => (tn!("Database"), tn!("Crea nuovo database…"), ""),
            NewTable => (tn!("Struttura"), tn!("Nuova tabella…"), ""),
            NewView => (tn!("Struttura"), tn!("Nuova vista…"), ""),
            EditStructure => (tn!("Struttura"), tn!("Modifica struttura"), ""),
            RenameTable => (tn!("Struttura"), tn!("Rinomina tabella…"), ""),
            TruncateTable => (tn!("Struttura"), tn!("Svuota tabella…"), ""),
            DropTable => (tn!("Struttura"), tn!("Elimina tabella…"), ""),
            ImportData => (tn!("Dati"), tn!("Importa dati…"), ""),
            SaveEdits => (tn!("Dati"), tn!("Salva modifiche alla tabella"), "Ctrl+S"),
        };
        (tr(menu), tr(label), keys)
    }

    fn key(self) -> String {
        format!("cmd:{self:?}")
    }

    /// Works on the object selected in the navigator (its name goes next to the action).
    fn on_selection(self) -> bool {
        matches!(self, CreateDb | NewTable | NewView | EditStructure | RenameTable | TruncateTable | DropTable | ImportData | EditConn | DeleteConn | Connect | Reconnect | Disconnect | ToggleReadOnly)
    }
}

const READ_ONLY: &str = tn!("Connessione in sola lettura");
const SELECT_CONN: &str = tn!("Seleziona una connessione nel navigatore");
const NO_TAB: &str = tn!("Nessuna scheda aperta");
/// Editor SQL actions outside an editor.
const NOT_EDITOR: &str = tn!("Disponibile in un editor SQL");

/// Why an action can't be used now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Off {
    /// only shown: nothing is decided from its words
    pub why: &'static str,
    /// because the connection (or the kind of file) can only be read: shown with a padlock
    pub read_only: bool,
}

/// A palette group, in the order shown when nothing is typed.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord)]
pub(super) enum Group {
    Connections,
    Tables,
    Views,
    Collections,
    Databases,
    Schemas,
    Scripts,
    Snippets,
    Actions,
}

impl Group {
    fn label(self) -> &'static str {
        match self {
            Group::Connections => t!("Connessioni"),
            Group::Tables => t!("Tabelle"),
            Group::Views => t!("Viste"),
            Group::Collections => t!("Collezioni"),
            Group::Databases => tc!("più di uno", "Database"),
            Group::Schemas => t!("Schemi"),
            Group::Scripts => t!("Script salvati"),
            Group::Snippets => t!("Snippet"),
            Group::Actions => t!("Azioni"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum PAct {
    Cmd(Cmd),
    Conn(u64),
    Object(u64, Vec<Seg>),
    Script(PathBuf),
    Snippet(u64),
}

#[derive(Clone)]
pub(super) struct PItem {
    group: Group,
    title: String,
    /// connection, place or menu
    detail: String,
    shortcut: String,
    /// for "used recently"
    key: String,
    act: PAct,
    /// why it can't be used now
    disabled: Option<Off>,
    /// connections: the driver, for its logo
    driver: Option<&'static model::DriverInfo>,
}

impl PItem {
    /// Everything but the connections with their driver's logo.
    fn icon(&self) -> Icon {
        match self.group {
            Group::Actions if self.disabled.is_some_and(|o| o.read_only) => Icon::Lock,
            Group::Actions => Icon::Play,
            Group::Tables => Icon::Table,
            Group::Views => Icon::View,
            Group::Collections => Icon::Collection,
            Group::Databases | Group::Connections => Icon::Database,
            Group::Schemas => Icon::Schema,
            Group::Scripts => Icon::Script,
            Group::Snippets => Icon::Snippet,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Row {
    /// (label, how many match in all)
    Header(&'static str, usize),
    Item(usize),
}

pub(super) struct PaletteState {
    query: String,
    sel: usize,
    items: Vec<PItem>,
    rows: Vec<Row>,
    /// what `rows` was made for
    ranked: Option<String>,
    built: f64,
    scroll_sel: bool,
    /// the search `rows` was last made for, and whether the person moved the selection since
    last_query: String,
    moved: bool,
}

impl PaletteState {
    /// Test aid: a search already typed.
    pub(super) fn set_query(&mut self, q: &str) {
        self.query = q.to_string();
    }
}

// ------------------------------------------------------------------------------- search

/// Lower case, without accents (so "citta" finds "Città").
fn fold(s: &str) -> String {
    s.chars()
        .flat_map(|c| c.to_lowercase())
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' => 'a',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ò' | 'ó' | 'ô' | 'ö' | 'õ' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

/// How well `q` matches `t` (both already folded): higher is better, None when its letters
/// aren't all in `t` in order. A piece of the name ("fatt" in "gestionefatture") ranks above
/// scattered letters, the start of the name or of a word above the middle.
pub(super) fn fuzzy(q: &str, t: &str) -> Option<i32> {
    if q.is_empty() {
        return Some(0);
    }
    let qn = q.chars().count() as i32;
    let tn = t.chars().count() as i32;
    if let Some(pos) = t.find(q) {
        let boundary = t[..pos].chars().last().is_none_or(|c| !c.is_alphanumeric());
        let start = if pos == 0 { 60 } else if boundary { 40 } else { 20 };
        let exact = if tn == qn { 100 } else { 0 };
        return Some(100 + start + exact + qn * 10 - (tn - qn).min(40) / 4);
    }
    let tc: Vec<char> = t.chars().collect();
    let qc: Vec<char> = q.chars().collect();
    let mut best: Option<i32> = None;
    for start in 0..tc.len() {
        if tc[start] != qc[0] {
            continue;
        }
        let (mut ti, mut score, mut last) = (start, 0i32, None::<usize>);
        let mut ok = true;
        // every letter at the start of a word or right after the previous one ("gf" in gestione_fatture)
        let mut initials = true;
        for &c in &qc {
            while ti < tc.len() && tc[ti] != c {
                ti += 1;
            }
            if ti == tc.len() {
                ok = false;
                break;
            }
            let word_start = ti == 0 || !tc[ti - 1].is_alphanumeric();
            if let Some(l) = last {
                score += if ti == l + 1 { 8 } else { -((ti - l - 1).min(10) as i32) };
                initials &= ti == l + 1 || word_start;
            }
            if word_start {
                score += 10;
            }
            last = Some(ti);
            ti += 1;
        }
        if !ok {
            // a later start finds even fewer letters
            break;
        }
        // letters too far apart are no match ("ab" anywhere in a long name)
        let span = last.unwrap_or(start) - start + 1;
        if span > qc.len() * 3 + 2 && !initials {
            continue;
        }
        let s = score + qn * 5;
        best = Some(best.map_or(s, |b| b.max(s)));
    }
    best
}

/// Every word typed must match the title or, worth less, the detail (connection, menu).
fn score_item(it: &PItem, words: &[String]) -> Option<i32> {
    let title = fold(&it.title);
    let detail = fold(&it.detail);
    let mut total = 0;
    for w in words {
        total += match fuzzy(w, &title) {
            Some(s) => s * 2,
            None => fuzzy(w, &detail)?,
        };
    }
    // usable first
    if it.disabled.is_some() {
        total -= 30;
    }
    Some(total)
}

/// The rows of the list: the recently used matches first ("Recenti"), then one group per kind
/// (in a fixed order with nothing typed, else the best match first); each group shows its best
/// few, recently used ones higher.
pub(super) fn rank(items: &[PItem], query: &str, recent: &[String]) -> Vec<Row> {
    let words: Vec<String> = fold(query).split_whitespace().map(String::from).collect();
    let typed = !words.is_empty();
    let recency = |key: &str| recent.iter().position(|k| k == key);
    let scored: Vec<(usize, i32)> = items.iter().enumerate().filter_map(|(i, it)| score_item(it, &words).map(|s| (i, s))).collect();
    let mut rows = Vec::new();
    // used recently: newest first (when typing, only good matches)
    let mut rec: Vec<(usize, usize)> = scored.iter().filter_map(|&(i, _)| recency(&items[i].key).map(|r| (r, i))).collect();
    rec.sort();
    rec.truncate(if typed { 3 } else { 6 });
    let in_rec: HashSet<usize> = rec.iter().map(|x| x.1).collect();
    if !rec.is_empty() {
        rows.push(Row::Header(t!("Recenti"), rec.len()));
        rows.extend(rec.iter().map(|x| Row::Item(x.1)));
    }
    let mut groups: Vec<(Group, i32, Vec<(usize, i32)>)> = Vec::new();
    for &(i, s) in &scored {
        if in_rec.contains(&i) {
            continue;
        }
        // a small push for things used before
        let s = s + recency(&items[i].key).map_or(0, |r| 30 - r.min(30) as i32);
        let g = items[i].group;
        match groups.iter_mut().find(|x| x.0 == g) {
            Some(x) => {
                x.1 = x.1.max(s);
                x.2.push((i, s));
            }
            None => groups.push((g, s, vec![(i, s)])),
        }
    }
    if typed {
        groups.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    } else {
        groups.sort_by_key(|g| g.0);
    }
    let cap = if typed { 8 } else { 5 };
    for (g, _, mut members) in groups {
        if !typed && g == Group::Actions {
            // with nothing typed the actions keep the menus' order
            members.sort_by_key(|m| m.0);
        } else {
            members.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| items[a.0].title.to_lowercase().cmp(&items[b.0].title.to_lowercase())));
        }
        rows.push(Row::Header(g.label(), members.len()));
        rows.extend(members.iter().take(cap).map(|m| Row::Item(m.0)));
    }
    rows
}

// ------------------------------------------------------------------------------- the app

impl App {
    /// Why an action can't be used now (None: it can).
    pub(super) fn cmd_off(&self, cmd: Cmd) -> Option<Off> {
        let has_tab = !self.tabs.is_empty();
        let sel = self.selected.clone();
        let sel_conn = sel.as_ref().map(|s| s.0);
        let conn = sel_conn.and_then(|c| self.conn(c));
        let ro = conn.is_some_and(|c| c.read_only);
        let kind = conn.map(|c| c.kind).unwrap_or_default();
        let last = sel.as_ref().and_then(|s| s.1.last().cloned());
        let st = sel_conn.map(|c| self.state(c)).unwrap_or(ConnState::Disconnected);
        // `why`: marked with tn!, translated here
        let need = |ok: bool, why: &'static str| (!ok).then(|| Off { why: tr(why), read_only: false });
        let writable = |ro: bool| ro.then(|| Off { why: tr(READ_ONLY), read_only: true });
        let structure = |ok: bool, what: &'static str| -> Option<Off> {
            // off because of the connection, or of CSV files: both can only be read
            need(ok, what).or_else(|| sel_conn.and_then(|c| self.structure_off(c, kind)).map(|why| Off { why, read_only: true }))
        };
        match cmd {
            Save | SaveAs | CloseTab | ExportCsv | CopyValue => need(has_tab, NO_TAB),
            CloseAll => need(has_tab, NO_TAB),
            ExportConns => need(!self.store.connections.is_empty(), tn!("Nessuna connessione da esportare")),
            Refresh => need(sel.is_some(), tn!("Seleziona un oggetto nel navigatore")),
            EditConn | DeleteConn | ToggleReadOnly => need(conn.is_some(), SELECT_CONN),
            NextTab => need(self.tabs.len() > 1, tn!("C'è una sola scheda aperta")),
            SearchResults => need(has_tab, NO_TAB),
            RunStatement | RunScript => need(self.editor_in_front(), NOT_EDITOR),
            Format => need(self.can_format(), NOT_EDITOR),
            Connect => need(conn.is_some(), SELECT_CONN).or_else(|| need(st != ConnState::Connected, tn!("Già connessa"))),
            Reconnect | Disconnect => need(conn.is_some(), SELECT_CONN).or_else(|| need(st == ConnState::Connected, tn!("Non connessa"))),
            DisconnectAll => need(!self.live.is_empty(), tn!("Nessuna connessione aperta")),
            ClearHistory => need(self.history.available(), tn!("Cronologia non disponibile")),
            CreateDb => {
                let server = matches!(kind, DriverKind::MySql | DriverKind::Postgres | DriverKind::SqlServer | DriverKind::MongoDb);
                need(conn.is_some(), SELECT_CONN).or_else(|| need(server, tn!("Non disponibile per questo tipo di database"))).or_else(|| writable(ro))
            }
            NewTable => structure(
                !kind.is_mongo() && last.as_ref().is_some_and(|s| matches!(s.kind, NodeKind::Database | NodeKind::Schema) || (s.kind == NodeKind::Folder && s.name == "tables")),
                tn!("Seleziona un database, uno schema o la cartella Tabelle nel navigatore"),
            ),
            NewView => structure(
                !kind.is_mongo() && last.as_ref().is_some_and(|s| s.kind == NodeKind::Schema || (s.kind == NodeKind::Folder && s.name == "views")),
                tn!("Seleziona uno schema o la cartella Viste nel navigatore"),
            ),
            EditStructure => need(!kind.is_mongo() && last.as_ref().is_some_and(|s| s.kind == NodeKind::Table), tn!("Seleziona una tabella nel navigatore")),
            RenameTable | TruncateTable | DropTable => structure(!kind.is_mongo() && last.as_ref().is_some_and(|s| s.kind == NodeKind::Table), tn!("Seleziona una tabella nel navigatore")),
            ImportData => need(last.as_ref().is_some_and(|s| matches!(s.kind, NodeKind::Table | NodeKind::Collection)), tn!("Seleziona una tabella o una collezione nel navigatore")).or_else(|| writable(ro)),
            SaveEdits => {
                let tab = self.tabs.get(self.active_tab).filter(|t| matches!(t.kind, TabKind::Data { .. }));
                let tab_ro = tab.and_then(|t| t.conn).and_then(|c| self.conn(c)).is_some_and(|c| c.read_only);
                need(tab.is_some_and(|t| !t.edits.is_empty()), tn!("Nessuna modifica da salvare nella scheda in primo piano")).or_else(|| writable(tab_ro))
            }
            _ => None,
        }
    }

    /// Does an action (from the menus or the palette). Actions that can't be used now do nothing.
    pub(super) fn run_cmd(&mut self, ctx: &egui::Context, cmd: Cmd) {
        if self.cmd_off(cmd).is_some() {
            return;
        }
        let sel = self.selected.clone();
        let sel_conn = sel.as_ref().map(|s| s.0);
        let kind = sel_conn.and_then(|c| self.conn(c)).map(|c| c.kind).unwrap_or_default();
        match cmd {
            NewScript => self.open_script(None),
            OpenFile => {
                if let Some(p) = rfd::FileDialog::new().add_filter("Script", &["sql", "js", "txt"]).pick_file() {
                    self.open_file(p);
                }
            }
            Save => self.save_tab(ctx, self.active_tab, false),
            SaveAs => self.save_tab(ctx, self.active_tab, true),
            CloseTab => {
                self.tabs.remove(self.active_tab);
                self.active_tab = self.active_tab.saturating_sub(1);
            }
            CloseAll => self.close_all_tabs(),
            ExportCsv => self.export_tab(ctx, self.active_tab),
            ExportConns => self.conn_export = Some(ConnExport::new(self.store.connections.iter().map(|c| c.id))),
            ImportConns => self.start_conn_import(ctx),
            ImportDbeaver => {
                let found: Vec<(String, PathBuf)> = crate::dbeaver::workspaces().iter().flat_map(|w| crate::dbeaver::files_in(w)).collect();
                self.open_dbeaver_files(found, crate::dbeaver::workspace_candidates());
            }
            Refresh => {
                if let Some((c, p)) = sel {
                    self.refresh_node(ctx, c, p);
                }
            }
            Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            CopyValue => {
                if let Some(t) = self.tabs.get(self.active_tab) {
                    if let (Some((r, c)), Some(rs)) = (t.grid.selected, t.results.get(t.active_result)) {
                        ctx.copy_text(rs.rows[r][c].clone().unwrap_or_default());
                    }
                }
            }
            EditConn => {
                if let Some(id) = sel_conn {
                    self.fill_password(id);
                    if let Some(c) = self.conn(id).cloned() {
                        self.wizard = Some(Wizard::edit(c));
                    }
                }
            }
            DeleteConn => self.confirm_delete = sel_conn,
            Uuid => {
                let u = make_uuid();
                ctx.copy_text(u.clone());
                self.toast(ctx, tf!("UUID copiato: {uuid}", uuid = u), true);
            }
            OpenObject => self.focus_filter = true,
            NextTab => self.active_tab = (self.active_tab + 1) % self.tabs.len(),
            SearchMeta => {
                self.focus_filter = true;
                self.show_left = true;
            }
            SearchResults => self.toast(ctx, t!("Usa il campo 'Cerca nei risultati' sopra la griglia"), true),
            OpenEditor => self.open_editor(None),
            RunStatement => self.run_tab(ctx, self.active_tab, false),
            RunScript => self.run_tab(ctx, self.active_tab, true),
            Format => self.format_active(ctx),
            NewConn => self.wizard = Some(Wizard::new()),
            Drivers => self.drivers_open = true,
            Connect => {
                if let Some(c) = sel_conn {
                    self.toggle_expand(ctx, c, vec![], Some(true));
                }
            }
            Reconnect => {
                if let Some(c) = sel_conn {
                    self.reconnect(ctx, c);
                }
            }
            Disconnect => {
                if let Some(c) = sel_conn {
                    self.disconnect(c);
                }
            }
            DisconnectAll => {
                let ids: Vec<u64> = self.live.keys().copied().collect();
                for i in ids {
                    self.disconnect(i);
                }
            }
            ToggleReadOnly => {
                if let Some(c) = sel_conn {
                    if let Some(cfg) = self.store.connections.iter_mut().find(|x| x.id == c) {
                        cfg.read_only = !cfg.read_only;
                    }
                    self.store.save();
                    self.reconnect(ctx, c);
                }
            }
            ShowConnections => self.show_left = !self.show_left,
            ShowFiles => self.show_files = !self.show_files,
            ShowSide => self.show_right = !self.show_right,
            Snippets => {
                self.show_right = true;
                self.right_tab = RightTab::Snippets;
            }
            History => self.show_history(),
            ThemeLight => self.set_theme(ctx, "chiaro"),
            ThemeDark => self.set_theme(ctx, "scuro"),
            ThemeAuto => self.set_theme(ctx, "auto"),
            ResetLayout => {
                self.show_left = true;
                self.show_right = true;
                self.show_files = true;
            }
            Prefs => self.prefs_open = true,
            CheckUpdates => update::check(self.upd_tx.clone(), ctx.clone(), true),
            Diagnostics => self.open_diagnostics(ctx),
            LogFolder => {
                let d = crate::applog::dir();
                let _ = std::fs::create_dir_all(&d);
                if let Err(e) = crate::platform::open(&d.to_string_lossy()) {
                    self.toast(ctx, e, false);
                }
            }
            About => self.about_open = true,
            SampleDb => {
                let _ = std::fs::remove_file(crate::sample::sample_path());
                let id = self.store.next_id;
                self.store.next_id += 1;
                if let Some(c) = crate::sample::sample_connection(id) {
                    let old: Vec<u64> = self.store.connections.iter().filter(|x| x.sample).map(|x| x.id).collect();
                    for o in old {
                        self.disconnect(o);
                    }
                    self.store.connections.retain(|x| !x.sample);
                    self.store.connections.push(c);
                    self.store.save();
                    self.toast(ctx, t!("Database di esempio creato"), true);
                }
            }
            ClearHistory => {
                self.show_history();
                self.hist.clear_ask = true;
            }
            CreateDb => {
                if let Some(c) = sel_conn {
                    let refresh = if kind == DriverKind::MongoDb { vec![] } else { vec![Seg::new(NodeKind::Folder, "databases")] };
                    self.open_create_db(c, kind, refresh, None);
                }
            }
            NewTable | NewView | EditStructure | RenameTable | TruncateTable | DropTable | ImportData => {
                let Some((c, node)) = sel else { return };
                let Some(last) = node.last().cloned() else { return };
                match cmd {
                    NewTable => {
                        let folder = if last.kind == NodeKind::Folder { node.clone() } else { structure::folder_path(kind, &node, "tables", None) };
                        self.open_table_editor(ctx, c, kind, folder, true);
                    }
                    NewView => {
                        let folder = if last.kind == NodeKind::Folder { node.clone() } else { structure::folder_path(kind, &node, "views", None) };
                        self.open_new_view(c, kind, folder);
                    }
                    EditStructure => self.open_table_editor(ctx, c, kind, node.clone(), false),
                    RenameTable => {
                        let mut d = structure::Dlg::new(c, kind, structure::DlgOp::RenameTable, node.clone());
                        d.name = last.name.clone();
                        self.struct_dlg = Some(d);
                    }
                    TruncateTable => self.ask_truncate(c, kind, node.clone()),
                    DropTable => self.ask_delete(c, kind, node.clone()),
                    _ => self.start_import(ctx, c, node.clone(), kind, &last.name, false),
                }
            }
            SaveEdits => self.save_edits(ctx, self.active_tab),
        }
    }

    /// Ctrl+P: opens (or closes) the palette. The names of open connections that aren't known
    /// yet are asked for in the background.
    pub(super) fn toggle_palette(&mut self, ctx: &egui::Context) {
        if self.palette.take().is_some() {
            return;
        }
        let missing: Vec<u64> = self.live.iter().filter(|(id, l)| l.state == ConnState::Connected && !self.names.contains_key(id)).map(|(id, _)| *id).collect();
        for id in missing {
            self.send(ctx, id, Job::Names);
        }
        let now = ctx.input(|i| i.time);
        let items = self.palette_items();
        self.palette = Some(PaletteState { query: String::new(), sel: 0, items, rows: Vec::new(), ranked: None, built: now, scroll_sel: false, last_query: String::new(), moved: false });
    }

    /// Everything the palette can find, as it is now.
    fn palette_items(&self) -> Vec<PItem> {
        let mut v = Vec::new();
        let target = self.selected.as_ref().and_then(|(c, path)| {
            let name = path.iter().rev().find(|s| s.kind != NodeKind::Folder).map(|s| s.name.clone()).or_else(|| self.conn(*c).map(|c| c.name.clone()))?;
            Some(name)
        });
        for &cmd in ALL {
            let (menu, label, sc) = cmd.info();
            let detail = match (&target, cmd.on_selection()) {
                (Some(t), true) => tf!("{menu} · «{nome}»", menu = menu, nome = t),
                _ => menu.to_string(),
            };
            v.push(PItem { group: Group::Actions, title: label.into(), detail, shortcut: theme::kbd(sc), key: cmd.key(), act: PAct::Cmd(cmd), disabled: self.cmd_off(cmd), driver: None });
        }
        for c in &self.store.connections {
            let mut detail = c.display_detail();
            if let Some(e) = c.environment_name() {
                detail = format!("{e} · {detail}");
            }
            v.push(PItem { group: Group::Connections, title: c.name.clone(), detail, shortcut: String::new(), key: format!("conn:{}", c.id), act: PAct::Conn(c.id), disabled: None, driver: Some(c.driver()) });
        }
        // objects: the ones loaded in the navigator, and the ones learnt in the background
        let mut seen: HashSet<(u64, String)> = HashSet::new();
        let mut add = |v: &mut Vec<PItem>, conn: u64, path: Vec<Seg>| {
            let Some(last) = path.last() else { return };
            let group = match last.kind {
                NodeKind::Table => Group::Tables,
                NodeKind::View => Group::Views,
                NodeKind::Collection => Group::Collections,
                NodeKind::Database => Group::Databases,
                NodeKind::Schema => Group::Schemas,
                _ => return,
            };
            let Some(c) = self.conn(conn) else { return };
            let key = path_key(&path);
            if !seen.insert((conn, key.clone())) {
                return;
            }
            let place: Vec<&str> = path[..path.len() - 1].iter().filter(|s| s.kind != NodeKind::Folder).map(|s| s.name.as_str()).collect();
            let detail = if place.is_empty() { c.name.clone() } else { format!("{} · {}", c.name, place.join(" › ")) };
            v.push(PItem { group, title: last.name.clone(), detail, shortcut: String::new(), key: format!("obj:{conn}:{key}"), act: PAct::Object(conn, path), disabled: None, driver: None });
        };
        let mut nodes: Vec<(&(u64, String), &TreeNode)> = self.tree.iter().collect();
        nodes.sort_by(|a, b| a.0.cmp(b.0));
        for ((conn, _), node) in nodes {
            for ch in node.children.iter().flatten() {
                let mut p = node.path.clone();
                p.push(ch.seg.clone());
                add(&mut v, *conn, p);
            }
        }
        let mut names: Vec<(&u64, &db::Names)> = self.names.iter().collect();
        names.sort_by_key(|n| *n.0);
        for (conn, n) in names {
            for p in &n.objects {
                add(&mut v, *conn, p.clone());
            }
        }
        for s in &self.scripts {
            let title = s.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
            let conn = self.store.script_conns.get(&s.to_string_lossy().to_string()).and_then(|c| self.conn(*c)).map(|c| c.name.clone());
            let detail = conn.map(|c| format!("Script · {c}")).unwrap_or_else(|| "Script".into());
            v.push(PItem { group: Group::Scripts, title, detail, shortcut: String::new(), key: format!("script:{}", s.display()), act: PAct::Script(s.clone()), disabled: None, driver: None });
        }
        for s in &self.snippets.snippets {
            let detail = format!("{} · {}", s.abbrev, crate::snippets::scope_label(&s.scope));
            v.push(PItem { group: Group::Snippets, title: s.name.clone(), detail, shortcut: String::new(), key: format!("snip:{}", s.id), act: PAct::Snippet(s.id), disabled: None, driver: None });
        }
        v
    }

    /// Selects an object in the navigator: its connection's folders and the nodes above it
    /// opened (loading them if needed), the row scrolled into view once drawn.
    pub(super) fn reveal_in_tree(&mut self, ctx: &egui::Context, conn: u64, path: Vec<Seg>) {
        self.show_left = true;
        self.filter.clear();
        let mut folder = self.conn(conn).and_then(|c| c.folder);
        for _ in 0..=self.store.folders.len() {
            let Some(f) = folder else { break };
            let parent = self.store.folders.iter_mut().find(|x| x.id == f).map(|x| {
                x.open = true;
                x.parent
            });
            folder = parent.flatten();
        }
        // the connection itself opens too (it connects, as a double click does)
        let upto = if path.is_empty() { 0 } else { path.len() - 1 };
        for i in 0..=upto {
            self.toggle_expand(ctx, conn, path[..i].to_vec(), Some(true));
        }
        self.select(ctx, conn, path);
        self.tree_active = true;
        self.reveal = true;
    }

    fn palette_activate(&mut self, ctx: &egui::Context, it: PItem) {
        if let Some(off) = &it.disabled {
            self.toast(ctx, format!("{}: {}", it.title, off.why), false);
            return;
        }
        self.palette = None;
        self.store.palette_recent.retain(|k| *k != it.key);
        self.store.palette_recent.insert(0, it.key.clone());
        self.store.palette_recent.truncate(30);
        self.store.save();
        match it.act {
            PAct::Cmd(c) => self.run_cmd(ctx, c),
            PAct::Conn(id) => self.reveal_in_tree(ctx, id, vec![]),
            PAct::Object(conn, path) => {
                let open = path.last().is_some_and(|s| matches!(s.kind, NodeKind::Table | NodeKind::View | NodeKind::Collection));
                self.reveal_in_tree(ctx, conn, path.clone());
                if open {
                    self.open_data(ctx, conn, path);
                }
            }
            PAct::Script(p) => match self.tabs.iter().position(|t| t.file.as_ref() == Some(&p)) {
                Some(i) => self.active_tab = i,
                None => {
                    let conn = self.store.script_conns.get(&p.to_string_lossy().to_string()).copied().filter(|c| self.conn(*c).is_some());
                    self.open_file_for(p, conn);
                    self.active_tab = self.tabs.len().saturating_sub(1);
                }
            },
            PAct::Snippet(id) => {
                let Some(s) = self.snippets.get(id).cloned() else { return };
                if !self.editor_in_front() {
                    self.open_editor(None);
                }
                let idx = self.active_tab;
                if let Some(tab) = self.tabs.get_mut(idx).filter(|t| matches!(t.kind, TabKind::Script)) {
                    let (a, b) = tab.selection.map(|(x, y)| (x.min(y), x.max(y))).unwrap_or((tab.cursor, tab.cursor));
                    super::snippets::insert_snippet(ctx, tab, a, b, &s);
                }
            }
        }
    }

    /// The palette window: a search box in the middle of the window and the list under it.
    pub(super) fn palette_window(&mut self, ctx: &egui::Context) {
        if self.palette.is_none() {
            return;
        }
        let p = self.p;
        let now = ctx.input(|i| i.time);
        // names arriving in the background, connections opened: the list follows (once a second)
        if self.palette.as_ref().is_some_and(|st| now - st.built > 1.0) {
            let items = self.palette_items();
            if let Some(st) = self.palette.as_mut() {
                st.items = items;
                st.built = now;
                st.ranked = None;
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
        let recent = self.store.palette_recent.clone();
        let Some(st) = self.palette.as_mut() else { return };
        if st.ranked.as_deref() != Some(st.query.as_str()) {
            let keep = match st.rows.get(st.sel) {
                Some(Row::Item(i)) => st.items.get(*i).map(|x| x.key.clone()),
                _ => None,
            };
            if st.last_query != st.query {
                st.moved = false;
                st.last_query = st.query.clone();
            }
            st.rows = rank(&st.items, &st.query, &recent);
            st.ranked = Some(st.query.clone());
            let first_item = st.rows.iter().position(|r| matches!(r, Row::Item(_))).unwrap_or(0);
            // the best match is chosen, unless the person picked another one (kept when the
            // list grows in the background)
            st.sel = match keep.filter(|_| st.moved) {
                Some(k) => st.rows.iter().position(|r| matches!(r, Row::Item(i) if st.items[*i].key == k)).unwrap_or(first_item),
                None => first_item,
            };
        }
        // keys: arrows, page up / down, Enter, Esc (taken before the search box sees them)
        let (up, down, pgup, pgdn, enter, esc) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::PageUp),
                i.consume_key(Modifiers::NONE, Key::PageDown),
                i.consume_key(Modifiers::NONE, Key::Enter),
                i.consume_key(Modifiers::NONE, Key::Escape),
            )
        });
        if esc {
            self.palette = None;
            return;
        }
        let items: Vec<usize> = st.rows.iter().enumerate().filter(|(_, r)| matches!(r, Row::Item(_))).map(|(n, _)| n).collect();
        if !items.is_empty() {
            let pos = items.iter().position(|&n| n == st.sel).unwrap_or(0);
            let step: i64 = if up { -1 } else if down { 1 } else if pgup { -8 } else if pgdn { 8 } else { 0 };
            if step != 0 {
                let next = (pos as i64 + step).clamp(0, items.len() as i64 - 1) as usize;
                st.sel = items[next];
                st.scroll_sel = true;
                st.moved = true;
            }
        }
        let mut chosen: Option<PItem> = if enter {
            match st.rows.get(st.sel) {
                Some(Row::Item(i)) => st.items.get(*i).cloned(),
                _ => None,
            }
        } else {
            None
        };
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::new("command-palette")).show(ctx, |ui| {
            ui.set_width(640.0);
            let r = ui.add(
                egui::TextEdit::singleline(&mut st.query)
                    .hint_text(t!("Cerca connessioni, tabelle, collezioni, script, snippet e azioni…"))
                    .font(FontId::proportional(15.0))
                    .margin(Margin::symmetric(8, 6))
                    .desired_width(f32::INFINITY),
            );
            r.request_focus();
            ui.add_space(6.0);
            egui::ScrollArea::vertical().id_salt("palette-list").max_height(440.0).min_scrolled_height(440.0).auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if !st.rows.iter().any(|r| matches!(r, Row::Item(_))) {
                    ui.add_space(12.0);
                    ui.label(RichText::new(t!("Nessun risultato.")).color(p.weak));
                }
                for (n, row) in st.rows.iter().enumerate() {
                    match row {
                        Row::Header(label, count) => {
                            ui.add_space(if n == 0 { 2.0 } else { 8.0 });
                            let shown = st.rows[n + 1..].iter().take_while(|r| matches!(r, Row::Item(_))).count();
                            let text = if *count > shown { tf!("{gruppo}  ·  {visibili} di {totale}", gruppo = label.to_uppercase(), visibili = shown, totale = count) } else { label.to_uppercase() };
                            ui.label(RichText::new(text).font(semibold(11.0)).color(p.weak));
                            ui.add_space(3.0);
                        }
                        Row::Item(i) => {
                            let it = &st.items[*i];
                            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
                            let selected = st.sel == n;
                            if selected {
                                ui.painter().rect_filled(rect, CornerRadius::same(6), p.accent_soft);
                            } else if resp.hovered() {
                                ui.painter().rect_filled(rect, CornerRadius::same(6), p.hover);
                            }
                            let icon_rect = egui::Rect::from_center_size(rect.left_center() + vec2(18.0, 0.0), Vec2::splat(18.0));
                            match it.driver {
                                Some(d) => crate::logos::db_icon(ui.painter(), icon_rect, d, &p, false),
                                None => {
                                    icons::paint(ui.painter(), icon_rect.shrink(1.0), it.icon(), &p);
                                }
                            }
                            let off = it.disabled.is_some();
                            let left = rect.left() + 38.0;
                            let mut right = rect.right() - 10.0;
                            if !it.shortcut.is_empty() {
                                let g = ui.painter().layout_no_wrap(it.shortcut.clone(), FontId::proportional(12.0), p.weak);
                                right -= g.size().x;
                                ui.painter().galley(egui::pos2(right, rect.center().y - g.size().y / 2.0), g, p.weak);
                                right -= 14.0;
                            }
                            let title_col = if off { p.weak } else { p.text };
                            let tg = ui.painter().layout_no_wrap(it.title.clone(), FontId::proportional(14.0), title_col);
                            let title_w = tg.size().x.min((right - left) * 0.6);
                            let clip = egui::Rect::from_min_max(egui::pos2(left, rect.top()), egui::pos2(left + title_w, rect.bottom()));
                            ui.painter().with_clip_rect(clip).galley(egui::pos2(left, rect.center().y - tg.size().y / 2.0), tg, title_col);
                            let (detail, dcol) = match &it.disabled {
                                Some(off) => (off.why.to_string(), p.folder),
                                None => (it.detail.clone(), p.weak),
                            };
                            let dl = left + title_w + 10.0;
                            if right > dl + 20.0 {
                                let dg = ui.painter().layout_no_wrap(detail, FontId::proportional(12.0), dcol);
                                let clip = egui::Rect::from_min_max(egui::pos2(dl, rect.top()), egui::pos2(right, rect.bottom()));
                                ui.painter().with_clip_rect(clip).galley(egui::pos2(dl, rect.center().y - dg.size().y / 2.0), dg, dcol);
                            }
                            let resp = match &it.disabled {
                                Some(off) => resp.on_hover_text(off.why),
                                None => resp,
                            };
                            if resp.hovered() && ui.input(|i| i.pointer.delta() != Vec2::ZERO) {
                                st.sel = n;
                                st.moved = true;
                            }
                            if resp.clicked() {
                                chosen = Some(it.clone());
                            }
                            if selected && st.scroll_sel {
                                resp.scroll_to_me(None);
                            }
                        }
                    }
                }
                st.scroll_sel = false;
            });
            ui.add_space(6.0);
            ui.label(RichText::new(theme::kbd(t!("↑ ↓ per scegliere · Invio per aprire · Esc per chiudere"))).small().color(p.weak));
        });
        if modal.should_close() {
            close = true;
        }
        if let Some(it) = chosen {
            self.palette_activate(ctx, it);
        } else if close {
            self.palette = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The padlock comes from the reason's kind, whatever its words are.
    #[test]
    fn read_only_actions_have_a_padlock_in_any_language() {
        let mut it = item(Group::Actions, "Nuova tabella…", "Struttura", "cmd:NewTable");
        assert!(it.icon() == Icon::Play);
        it.disabled = Some(Off { why: "Read-only connection", read_only: true });
        assert!(it.icon() == Icon::Lock);
        it.disabled = Some(Off { why: "sola lettura", read_only: false });
        assert!(it.icon() == Icon::Play);
    }

    fn item(group: Group, title: &str, detail: &str, key: &str) -> PItem {
        PItem { group, title: title.into(), detail: detail.into(), shortcut: String::new(), key: key.into(), act: PAct::Conn(0), disabled: None, driver: None }
    }

    #[test]
    fn fuzzy_matches() {
        assert!(fuzzy("fatt", "gestionefatture").is_some());
        assert!(fuzzy("gf", "gestione_fatture").is_some());
        assert!(fuzzy("xyz", "gestionefatture").is_none());
        // letters spread over a long name are no match
        assert!(fuzzy("az", "abcdefghijklmnopqrstuvwxyz").is_none());
        // the start of the name > the middle > scattered letters
        let a = fuzzy("fatt", "fatture").unwrap();
        let b = fuzzy("fatt", "gestionefatture").unwrap();
        let c = fuzzy("fatt", "f_a_t_t").unwrap();
        assert!(a > b && b > c, "{a} {b} {c}");
        assert!(fuzzy("clienti", "clienti").unwrap() > fuzzy("clienti", "clienti_old").unwrap());
        assert_eq!(fold("Città Ècole"), "citta ecole");
    }

    #[test]
    fn ranks_groups_and_recent() {
        let items = vec![
            item(Group::Tables, "gestionefatture", "Locale · shop", "t1"),
            item(Group::Tables, "fatture_old", "Locale · shop", "t2"),
            item(Group::Connections, "Produzione fatture", "", "c1"),
            item(Group::Actions, "Preferenze", "Finestra", "a1"),
            item(Group::Tables, "ordini", "Locale · shop", "t3"),
        ];
        let rows = rank(&items, "fatt", &[]);
        // the best match's group first; "ordini" and "Preferenze" don't match
        assert_eq!(rows[0], Row::Header("Tabelle", 2));
        assert_eq!(rows[1], Row::Item(1), "the start of the name first");
        assert_eq!(rows[2], Row::Item(0));
        assert!(!rows.contains(&Row::Item(3)) && !rows.contains(&Row::Item(4)));
        // used recently: on top, under "Recenti", and not twice
        let rows = rank(&items, "fatt", &["t1".into()]);
        assert_eq!(rows[0], Row::Header("Recenti", 1));
        assert_eq!(rows[1], Row::Item(0));
        assert_eq!(rows.iter().filter(|r| **r == Row::Item(0)).count(), 1);
        // nothing typed: every group, in the fixed order
        let rows = rank(&items, "", &[]);
        let headers: Vec<&str> = rows.iter().filter_map(|r| if let Row::Header(h, _) = r { Some(*h) } else { None }).collect();
        assert_eq!(headers, vec!["Connessioni", "Tabelle", "Azioni"]);
        // a word may match the detail (the connection)
        let rows = rank(&items, "shop ord", &[]);
        assert_eq!(rows.get(1), Some(&Row::Item(4)));
    }

    #[test]
    fn every_action_has_a_label() {
        let mut seen = HashSet::new();
        for c in ALL {
            let (menu, label, _) = c.info();
            assert!(!menu.is_empty() && !label.is_empty());
            assert!(seen.insert((menu, label)), "{label} twice");
        }
    }
}
