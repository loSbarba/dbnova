use crate::db::{self, Changes, Job, NodeInfo, NodeKind, Reply, ResultSet, Seg, TableMeta, Worker};
use crate::docview::{self, DocView};
use crate::grid::{self, Edits, GridState};
use crate::icons::{self, Icon};
use crate::model::{self, ConnectionConfig, DriverKind, Store};
use crate::theme::{self, Palette, semibold};
use crate::update;
use crate::wizard::{self, Wizard, WizardAction};
use egui::{Align, Color32, CornerRadius, FontId, Key, KeyboardShortcut, Layout, Margin, Modifiers, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, vec2};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

#[derive(PartialEq, Clone, Copy)]
enum ConnState {
    Disconnected,
    Connecting,
    Connected,
    Failed,
    /// it was connected, then the server stopped answering (the next action tries again)
    Lost,
}

struct Live {
    worker: Option<Worker>,
    state: ConnState,
    version: String,
    error: Option<String>,
    /// SSL "Se disponibile" ended up without encryption
    plain: bool,
    /// this attempt follows a lost connection (a failure means "still unreachable")
    after_lost: bool,
}

/// "Licenze di terze parti": the search, the sections it finds and the one shown.
struct LicensesDlg {
    search: String,
    found: Vec<usize>,
    /// the search `found` was made for
    last: String,
    selected: usize,
}

/// "Copia diagnostica": the text (already without names and secrets) and the last outcome of
/// copy / save.
struct DiagDlg {
    text: String,
    note: Option<(String, bool)>,
}

/// Who asked to connect when a certificate wasn't trusted.
#[derive(Clone, Copy, PartialEq)]
enum CertFor {
    Conn(u64),
    /// the connection window's "Tenta di stabilire una connessione"
    Wizard,
}

/// "Chiave del server SSH": unknown (asked) or changed (blocked).
struct SshKeyDlg {
    target: CertFor,
    name: String,
    info: crate::db::ssh::HostKeyInfo,
}

/// "Certificato non verificato": the server's certificate and what to do with it.
/// "Connessione non cifrata": the encryption isn't available towards another computer; nothing
/// of the login was sent, the person decides.
struct PlainDlg {
    target: CertFor,
    name: String,
    error: String,
}

struct CertDlg {
    target: CertFor,
    name: String,
    info: crate::db::tls::CertInfo,
    error: String,
    /// "Accetta qualsiasi certificato" asks once more
    confirm_any: bool,
}

#[derive(Default)]
struct TreeNode {
    expanded: bool,
    loading: bool,
    children: Option<Vec<NodeInfo>>,
    error: Option<String>,
    /// the node's own path (its children's paths start with it)
    path: Vec<Seg>,
}

mod structure;
mod dialogs;
mod startup;
mod worker;
mod center;
mod run;
mod tabs;
mod menu;
mod navigator;
mod dataview;
mod side;
mod conn_files;
mod certs;
mod updates;
mod autocomplete;
mod diagram;
mod widgets;
mod snippets;
mod history;
mod palette;
use self::center::*;
use self::tabs::*;
use self::dataview::*;
use self::autocomplete::*;
use self::diagram::*;
pub(crate) use self::widgets::{error_body, letters_centered, paint_pill, pill_galley, text_on};
use self::widgets::*;

#[derive(Clone)]
enum TabKind {
    Script,
    Data { path: Vec<Seg> },
    /// the table editor (a table, or where a new one goes)
    Structure { path: Vec<Seg> },
}

struct Tab {
    id: u64,
    title: String,
    conn: Option<u64>,
    kind: TabKind,
    text: String,
    filter: String,
    results: Vec<ResultSet>,
    active_result: usize,
    running: bool,
    error: Option<String>,
    last_ms: u128,
    grid: GridState,
    file: Option<PathBuf>,
    cursor: usize,
    selection: Option<(usize, usize)>,
    dirty: bool,
    // table / collection editor
    edits: Edits,
    sub: DataView,
    meta: Option<Result<TableMeta, String>>,
    related: HashMap<String, TableMeta>,
    limit: usize,
    show_value: bool,
    fetched_at: Option<chrono::DateTime<chrono::Local>>,
    saving: bool,
    props_section: u8,
    /// suggestion list open in the script editor / in the filter field
    ac: Option<Ac>,
    filter_ac: Option<Ac>,
    /// grid edits history for Ctrl+Z / Ctrl+Y
    undo: Vec<Edits>,
    redo: Vec<Edits>,
    /// after following a foreign key: the column to select, and the tab we came from
    follow_col: Option<String>,
    came_from: Option<u64>,
    /// reopened from the saved session: a table tab waits for a click to load its data
    restored: bool,
    /// cursor to put back in the editor once it is drawn
    restore_cursor: Option<usize>,
    /// the current run (replies of other runs are ignored), when it started and its time limit
    run_id: u64,
    run_started: Option<Instant>,
    run_limit: u64,
    /// "Annulla" was asked (or the time limit passed), and when
    cancel: Option<(CancelWhy, Instant)>,
    /// TabKind::Structure: the table editor
    editor: Option<Box<structure::Editor>>,
    /// a snippet just inserted: Tab / Maiusc+Tab move between its placeholders, Esc ends
    snip: Option<crate::snippets::Session>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum CancelWhy {
    User,
    /// the time limit, in seconds
    Timeout(u64),
}

/// The first line of a query stopped by its time limit.
fn over_limit(secs: u64) -> String {
    if secs == 1 { t!("Query interrotta dopo 1 secondo (limite di tempo).").into() } else { tf!("Query interrotta dopo {n} secondi (limite di tempo).", n = secs) }
}

/// The theme choices: (setting, label).
const THEMES: &[(&str, &str)] = &[("chiaro", tn!("Chiaro")), ("scuro", tn!("Scuro")), ("auto", tn!("Automatico (segui il sistema)"))];
/// The sections of Preferenze, in the list on the left: the name for `--demo prefs-…` and the
/// one shown.
const PREF_SECTIONS: [(&str, fn() -> &'static str); 6] = [
    ("generale", || t!("Generale")), // i18n:ok, the saved value
    ("formattazione", || t!("Formattazione")), // i18n:ok, the saved value
    ("schede", || t!("Schede")), // i18n:ok, the saved value
    ("cronologia", || t!("Cronologia")), // i18n:ok, the saved value
    ("protezioni", || t!("Protezioni")), // i18n:ok, the saved value
    ("password", || tc!("più di uno", "Password")),
];

/// An idle open connection is checked this often.
const KEEPALIVE: std::time::Duration = std::time::Duration::from_secs(45);

/// After asking the server to stop, how long to wait before giving up on the connection.
const CANCEL_GRACE_SECS: f64 = 5.0;

#[derive(PartialEq, Clone, Copy)]
enum DataView {
    Properties,
    Data,
    Diagram,
}

#[derive(PartialEq, Clone, Copy)]
enum RightTab {
    Details,
    History,
    Assistant,
    Snippets,
}

enum Act {
    Run(usize, bool),
    Close(usize),
    Save(usize, bool),
    Export(usize),
    Value(String, String),
    Reload(usize),
    Connect(u64),
    SaveEdits(usize),
    More(usize),
    /// (tab, redo)
    Undo(usize, bool),
    /// (tab, foreign-key column, value): open the record it points to
    Follow(usize, String, String),
    /// switch to the tab with this id
    GoToTab(u64),
    /// MongoDB document views: write one whole document change
    Docs(usize, db::DocOp),
    /// the person picked another MongoDB view: remember it for the next collections
    DocViewChosen(DocView, bool),
    /// "Pannello valore" opened or closed: the same in every data tab, and at the next start
    ValuePanel(bool),
    /// import a file into the table / collection of this tab
    Import(usize),
    /// a tab reopened from the last session was clicked: connect (and load a table)
    LoadRestored(usize),
    /// "Annulla": stop the tab's running query
    Cancel(usize),
    /// right click > "Salva come snippet": the selected text
    SaveSnippet(String),
    /// right click > "Formatta"
    Format,
}

/// File > Esporta connessioni (or "Esporta…" on a connection or folder).
struct ConnExport {
    /// the connections to put in the file
    selected: std::collections::BTreeSet<u64>,
    include_passwords: bool,
    pw1: String,
    pw2: String,
    error: Option<String>,
    /// put the snippets (changed or added ones) in the file; None: yes when there are some
    include_snippets: Option<bool>,
}

impl ConnExport {
    fn new(selected: impl IntoIterator<Item = u64>) -> ConnExport {
        ConnExport { selected: selected.into_iter().collect(), include_passwords: false, pw1: String::new(), pw2: String::new(), error: None, include_snippets: None }
    }
}

/// What waits for "Esegui comunque" in the confirmation window.
enum Pending {
    /// statements of a script tab (by tab id)
    Run { tab: u64, text: String },
    /// grid edits of a table tab
    Save { tab: u64 },
    /// one MongoDB document change
    Doc { tab: u64, op: db::DocOp },
}

/// "Confermi l'esecuzione?": risky statements (or any write on production) wait here.
struct RiskConfirm {
    conn_name: String,
    env: Option<&'static str>,
    color: Option<Color32>,
    items: Vec<crate::guard::Finding>,
    then: Pending,
}

/// "Importa da DBeaver…": the files read and what is in them.
struct DbvImport {
    files: Vec<(PathBuf, crate::dbeaver::Parsed)>,
    /// files that couldn't be read: (file, message)
    errors: Vec<(PathBuf, String)>,
    /// the workspaces looked in (shown when nothing was found)
    searched: Vec<PathBuf>,
}

/// What is being dragged in the connection tree.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    Conn(u64),
    Folder(u64),
}

/// "Crea nuovo database" (or, for MongoDB, a collection in an existing database).
struct CreateDb {
    conn: u64,
    kind: DriverKind,
    refresh: Vec<Seg>,
    /// MongoDB: create a collection in this existing database
    in_db: Option<String>,
    name: String,
    charset: String,
    collation: String,
    owner: String,
    /// PostgreSQL; empty: the server's default
    encoding: String,
    collection: String,
}

impl CreateDb {
    /// The statement that will run, shown in the dialog before creating.
    fn sql(&self) -> String {
        let q = |s: &str| db::quote_ident(self.kind, s);
        let js = |s: &str| serde_json::to_string(s).unwrap_or_default();
        match self.kind {
            DriverKind::MySql => {
                let mut s = format!("CREATE DATABASE {} CHARACTER SET {}", q(&self.name), self.charset);
                if !self.collation.trim().is_empty() {
                    s.push_str(&format!(" COLLATE {}", self.collation.trim()));
                }
                s
            }
            DriverKind::Postgres => {
                let mut s = format!("CREATE DATABASE {}", q(&self.name));
                if !self.owner.trim().is_empty() {
                    s.push_str(&format!(" OWNER {}", q(self.owner.trim())));
                }
                if !self.encoding.is_empty() {
                    s.push_str(&format!(" TEMPLATE template0 ENCODING '{}'", self.encoding));
                }
                s
            }
            DriverKind::SqlServer => format!("CREATE DATABASE {}", q(&self.name)),
            DriverKind::MongoDb => {
                let (db, coll) = match &self.in_db {
                    Some(d) => (d.clone(), self.name.clone()),
                    None => (self.name.clone(), self.collection.clone()),
                };
                format!("use {db}\ndb.runCommand({{create: {}}})", js(&coll))
            }
            _ => String::new(),
        }
    }

    fn valid(&self) -> bool {
        let ok = |s: &str| !s.trim().is_empty() && !s.contains(['\n', '\r']);
        ok(&self.name) && (self.kind != DriverKind::MongoDb || self.in_db.is_some() || ok(&self.collection))
    }
}

/// Dropping a database or collection: the name must be typed to confirm.
struct DropObj {
    conn: u64,
    what: &'static str,
    name: String,
    sql: String,
    refresh: Vec<Seg>,
    typed: String,
}

/// "Importa dati…": a file read into rows, shown before it is written to a table / collection.
struct ImportDlg {
    conn: u64,
    kind: DriverKind,
    /// the table / collection (for a new MongoDB collection: the database, see `new_coll`)
    path: Vec<Seg>,
    target: String,
    file: PathBuf,
    format: db::import::ImportFormat,
    empty_null: bool,
    data: Result<db::import::ImportData, String>,
    /// MongoDB: import into a new collection with this name, in the database at `path`
    new_coll: Option<String>,
}

impl ImportDlg {
    fn reload(&mut self) {
        self.data = db::import::read_file(&self.file, self.format, self.empty_null);
    }
}

/// "Crea nuovo utente" on the Utenti folder of a MySQL, PostgreSQL or SQL Server connection.
struct CreateUser {
    conn: u64,
    kind: DriverKind,
    refresh: Vec<Seg>,
    name: String,
    password: String,
    /// MySQL: where the user may connect from ('%' = anywhere)
    host: String,
    /// PostgreSQL: may create databases
    create_db: bool,
}

impl CreateUser {
    /// The statement; with `hide` the password is shown as dots (for the preview). PostgreSQL
    /// gets the password's verifier for its `version` (computed again each time: a new salt).
    fn sql(&self, hide: bool, version: (u32, u32, u32)) -> String {
        let pw = if hide {
            "•".repeat(self.password.chars().count().min(12))
        } else if self.kind == DriverKind::Postgres {
            db::pg_password_verifier(self.name.trim(), &self.password, version)
        } else {
            self.password.clone()
        };
        db::create_user_sql(self.kind, self.name.trim(), &pw, self.host.trim(), self.create_db)
    }
    fn valid(&self) -> bool {
        !self.name.trim().is_empty() && !self.password.is_empty() && (self.kind != DriverKind::MySql || !self.host.trim().is_empty())
    }
}

struct Toast {
    text: String,
    ok: bool,
    born: f64,
}

pub struct App {
    store: Store,
    p: Palette,
    title: String,
    live: HashMap<u64, Live>,
    tree: HashMap<(u64, String), TreeNode>,
    selected: Option<(u64, Vec<Seg>)>,
    filter: String,
    tabs: Vec<Tab>,
    active_tab: usize,
    next_tab: u64,
    tx: Sender<Reply>,
    rx: Receiver<Reply>,
    wizard: Option<Wizard>,
    show_left: bool,
    show_right: bool,
    show_files: bool,
    right_tab: RightTab,
    details: Option<(u64, Vec<Seg>, Result<Vec<(String, String)>, String>)>,
    toasts: Vec<Toast>,
    screenshot: Option<PathBuf>,
    frame_no: u64,
    shot_requested: bool,
    shot_done: Arc<AtomicBool>,
    /// one Dbnova per data folder: the requests of later starts (None: screenshot runs, or the
    /// channel couldn't be used)
    instance: Option<crate::instance::Instance>,
    /// frames left in which the window is asked again to come to the front (after un-minimizing)
    raise: u8,
    about_open: bool,
    prefs_open: bool,
    /// the section shown in Preferenze (index in `PREF_SECTIONS`)
    prefs_section: usize,
    drivers_open: bool,
    confirm_delete: Option<u64>,
    /// asking the password of a connection that doesn't save it: (connection, text, remember)
    /// (… and the user name, when it has to be asked too)
    pw_prompt: Option<(u64, String, bool, Option<String>)>,
    /// the SSH password / passphrase asked before connecting: (connection, text, remember)
    ssh_prompt: Option<(u64, String, bool)>,
    /// new folder or rename: (folder being renamed, or None for a new one; parent of a new one; name)
    folder_edit: Option<(Option<u64>, Option<u64>, String)>,
    /// asking before deleting a folder
    folder_delete: Option<u64>,
    /// "Esporta connessioni": (include passwords, file password, repeated, error)
    conn_export: Option<ConnExport>,
    /// "Importa connessioni": the file opened and what to do with each connection in it
    conn_import: Option<(String, crate::transfer::Bundle, Vec<crate::transfer::Row>)>,
    /// an encrypted file waiting for its password: (file name, content, password, error)
    conn_import_pw: Option<(String, String, String, Option<String>)>,
    /// asking the master password of the password file (Linux): (connection to open after, text, error)
    unlock: Option<(Option<u64>, String, Option<String>)>,
    /// Passwords the password store didn't take ("name: reason"): kept only for this session.
    pw_warn: Option<Vec<String>>,
    /// setting / changing / removing the master password (Linux): (new, repeated, error)
    master_dlg: Option<(String, String, Option<String>)>,
    create_db: Option<CreateDb>,
    create_user: Option<CreateUser>,
    import: Option<ImportDlg>,
    /// the live dashboard of one connection, under the editors
    dash: Option<crate::dashboard::Dash>,
    drop_obj: Option<DropObj>,
    /// (connection, new name)
    rename: Option<(u64, String)>,
    drivers_filter: String,
    value_view: Option<(String, String)>,
    scripts: Vec<PathBuf>,
    /// the run of each tab waiting for its result, for the history (by tab id)
    pending_history: HashMap<u64, PendingRun>,
    /// Finestra > Cronologia: the history file and the panel
    history: crate::history::History,
    hist: HistPanel,
    /// the database each connection's session is in after a USE / use (for the history)
    hist_db: HashMap<u64, String>,
    focus_filter: bool,
    demo_edit: bool,
    /// `--demo value`: the edit is a long text, shown in the open value panel (scrolling)
    demo_long: bool,
    demo_multi: bool,
    demo_suggest: bool,
    demo_follow: bool,
    /// test aid: MongoDB document view to show once the documents arrive
    demo_docs: Option<String>,
    /// (tab id, column, value)
    pending_follow: Option<(u64, String, String)>,
    /// table / column / collection names per connection, for suggestions
    names: HashMap<u64, db::Names>,
    /// self-update: newer release found by update::check, banner state
    upd_tx: Sender<update::Event>,
    upd_rx: Receiver<update::Event>,
    upd_release: Option<update::Release>,
    upd_busy: bool,
    /// the "Aggiornamento disponibile" window is wanted (set by every check that finds a newer
    /// version; cleared by "Più tardi" / X for this session only — nothing is saved)
    upd_popup: bool,
    /// screenshot / check runs: the update window never opens on its own
    check_mode: bool,
    /// risky statements waiting for "Esegui comunque"
    risk_confirm: Option<RiskConfirm>,
    /// the tabs are saved to / restored from session.json (never in screenshot runs, unless
    /// they use their own data folder)
    session_enabled: bool,
    /// what was last written to session.json, and when to look again
    session_last: String,
    session_next: f64,
    session_error: Option<String>,
    /// numbers the runs of queries and table loads
    next_run: u64,
    /// test aid: "running" / "timeout" / "cancel" demos (see start_demo)
    demo_runs: Option<String>,
    /// "Importa da DBeaver…" open, and its final summary
    dbv_import: Option<DbvImport>,
    /// the DBeaver import's summary, and what to check (per connection)
    dbv_summary: Option<(String, Vec<String>)>,
    /// frames drawn, and whether the "system theme unknown" line is already in the log
    frame_seen: u64,
    theme_fallback_logged: bool,
    /// "Certificato non verificato"
    cert_dlg: Option<CertDlg>,
    ssh_key_dlg: Option<SshKeyDlg>,
    plain_dlg: Option<PlainDlg>,
    /// "Continua questa volta": the connections allowed to go on without encryption until Dbnova
    /// is closed, with what it was accepted for (`ConnectionConfig::plain_fingerprint`)
    plain_once: HashMap<u64, String>,
    /// when each connection was last used (for the idle check) or pinged
    last_used: HashMap<u64, Instant>,
    /// Aiuto > Informazioni > Licenze di terze parti
    licenses: Option<LicensesDlg>,
    /// Aiuto > Copia diagnostica, and the graphics adapter it reports (read at start)
    diag: Option<DiagDlg>,
    gfx: Option<crate::diagnostics::Gfx>,
    /// connections that accept any certificate (ids): shown once after the update to 0.6.1, and
    /// after an import (true) that brought some
    cert_notice: Option<(Vec<u64>, bool)>,
    /// 0.7.0 structure: the SQL preview, the small forms, a table editor waiting to be closed
    ddl_preview: Option<structure::Preview>,
    struct_dlg: Option<structure::Dlg>,
    close_ask: Option<u64>,
    /// the navigator was clicked last (the Delete key then drops the selected object)
    tree_active: bool,
    /// test aids: a navigator node whose menu opens by itself, the structure demo running
    demo_menu: Option<Vec<Seg>>,
    demo_struct: Option<String>,
    /// a right click the demo makes there (move, press, release)
    demo_click: Option<(egui::Pos2, u8)>,
    /// test aid: the suggestions of the long-names demo open once its names are known
    demo_suggest_long: bool,
    /// test aid: the update window as a copy installed from the Linux .deb sees it
    demo_deb: bool,
    /// Finestra > Snippet: the library, the search, the snippet being edited, the one asking "elimina?"
    snippets: crate::snippets::Library,
    snip_search: String,
    snip_dlg: Option<SnipDlg>,
    snip_delete: Option<u64>,
    /// "Importa connessioni": also import the file's snippets
    conn_import_snippets: bool,
    /// Ctrl+P: the command palette, when open
    palette: Option<palette::PaletteState>,
    /// the selected navigator row is scrolled into view once it is drawn (after the palette)
    reveal: bool,
}

/// A run waiting for its result, to be written to the history.
struct PendingRun {
    conn: u64,
    conn_name: String,
    /// the database / schema the session was in when it started
    database: String,
    text: String,
    mongo: bool,
    /// when it started (ms since 1970) and the clock for the duration
    at: i64,
    started: Instant,
}

/// Finestra > Cronologia (the "Cronologia" tab of the side panel): search, filters, results.
#[derive(Default)]
struct HistPanel {
    search: String,
    conn: Option<u64>,
    /// index in history::PERIODS
    period: usize,
    outcome: Option<crate::history::Outcome>,
    entries: Vec<crate::history::Entry>,
    total: usize,
    /// what `entries` was asked for: the filter, the history's version, the question's number
    asked: Option<(crate::history::Filter, u64)>,
    waiting: Option<u64>,
    error: Option<String>,
    selected: Option<i64>,
    /// "Svuota cronologia" asks first
    clear_ask: bool,
    focus_search: bool,
}

/// "Nuovo snippet" / "Modifica snippet" (id 0: new).
struct SnipDlg {
    s: crate::snippets::Snippet,
    error: Option<String>,
}

fn path_key(path: &[Seg]) -> String {
    path.iter().map(|s| format!("{:?}:{}", s.kind, s.name)).collect::<Vec<_>>().join("/")
}

impl App {

    // ---------------------------------------------------------------- connections


    // ---------------------------------------------------------------- tabs

    // ---------------------------------------------------------------- saved session

    // ---------------------------------------------------------------- running queries

    // ---------------------------------------------------------------- replies

    // ---------------------------------------------------------------- shortcuts

    // ---------------------------------------------------------------- menu & toolbar

    // ---------------------------------------------------------------- left: navigator

    // ---------------------------------------------------------------- right panel

    // ---------------------------------------------------------------- center

    // ---------------------------------------------------------------- dialogs

}

impl eframe::App for App {
    /// Test aid: the demo's right click, as if made with the mouse.
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        let Some((pos, step)) = self.demo_click.as_mut() else { return };
        let pos = *pos;
        match *step {
            0 => raw.events.push(egui::Event::PointerMoved(pos)),
            1 | 2 => raw.events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Secondary, pressed: *step == 1, modifiers: Modifiers::NONE }),
            _ => {}
        }
        *step += 1;
        if *step > 2 {
            self.demo_click = None;
        }
    }

    /// Also runs while the window is minimized: a second start's request brings it back.
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let requests = self.instance.as_ref().map(|i| i.take()).unwrap_or_default();
        if !requests.is_empty() {
            for files in requests {
                self.open_paths(ctx, files);
            }
            self.raise_window(ctx, frame);
            self.raise = 3;
        } else if self.raise > 0 && !ctx.input(|i| i.viewport().minimized.unwrap_or(false)) {
            // the window manager may un-minimize after the first request: the focus once more
            self.raise -= 1;
            if self.raise == 0 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.follow_theme(&ctx);
        self.poll(&ctx);
        self.watch_runs(&ctx);
        self.keepalive(&ctx);
        self.poll_dashboard(&ctx);
        if let Some((id, col, val)) = self.pending_follow.take() {
            if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
                self.follow_link(&ctx, i, &col, &val);
            }
        }
        self.shortcuts(&ctx);
        let p = self.p;

        egui::Panel::top("menubar")
            .frame(egui::Frame::new().fill(p.surface).inner_margin(Margin::symmetric(8, 3)))
            .show_separator_line(false)
            .show(ui, |ui| self.menu_bar(ui));
        // the thin banner is the reminder once the update window has been closed (or while it waits)
        let popup_showing = self.upd_popup && !self.check_mode && self.window_free();
        if self.upd_release.is_some() && !popup_showing {
            egui::Panel::top("updatebar")
                .frame(egui::Frame::new().fill(p.surface).inner_margin(Margin::symmetric(10, 5)).stroke(Stroke::new(1.0, p.border)))
                .show_separator_line(false)
                .show(ui, |ui| self.update_bar(ui, &ctx));
        }
        egui::Panel::top("toolbar")
            .frame(egui::Frame::new().fill(p.surface).inner_margin(Margin::symmetric(8, 4)).stroke(Stroke::new(1.0, p.border)))
            .show_separator_line(false)
            .show(ui, |ui| self.toolbar(ui));
        egui::Panel::bottom("statusbar")
            .frame(egui::Frame::new().fill(p.surface).inner_margin(Margin::symmetric(10, 4)).stroke(Stroke::new(1.0, p.border)))
            .show_separator_line(false)
            .show(ui, |ui| self.status_bar(ui));
        if self.show_left {
            egui::Panel::left("left")
                .resizable(true)
                .default_size(370.0)
                .min_size(220.0)
                .show_separator_line(false)
                .frame(egui::Frame::new().fill(p.bg).inner_margin(Margin { left: 8, right: 4, top: 8, bottom: 8 }))
                .show(ui, |ui| self.left_panel(ui));
        }
        if self.show_right {
            egui::Panel::right("right")
                .resizable(true)
                .default_size(360.0)
                .min_size(220.0)
                .show_separator_line(false)
                .frame(egui::Frame::new().fill(p.bg).inner_margin(Margin { left: 4, right: 8, top: 8, bottom: 8 }))
                .show(ui, |ui| card(ui, &p, |ui| self.right_panel(ui)));
        }
        if self.dash.is_some() {
            let mut close = false;
            egui::Panel::bottom("dashboard")
                .resizable(true)
                .default_size(270.0)
                .min_size(170.0)
                .show_separator_line(false)
                .frame(egui::Frame::new().fill(p.bg).inner_margin(Margin { left: 4, right: 4, top: 0, bottom: 8 }))
                .show(ui, |ui| {
                    card(ui, &p, |ui| {
                        if let Some(d) = &mut self.dash {
                            close = crate::dashboard::show(ui, &p, d);
                        }
                    });
                });
            if close {
                self.dash = None;
            }
        }
        egui::CentralPanel::no_frame().show(ui, |ui| {
            egui::Frame::new().fill(p.bg).inner_margin(Margin { left: 4, right: 4, top: 8, bottom: 8 }).show(ui, |ui| {
                card(ui, &p, |ui| self.center(ui));
            });
        });
        self.dialogs(&ctx);
        self.palette_window(&ctx);
        self.update_popup(&ctx);
        // the tabs are written a few seconds after each change (so a crash loses little)
        if self.session_enabled && self.store.restore_tabs {
            let now = ctx.input(|i| i.time);
            self.save_session(false, now);
            ctx.request_repaint_after(std::time::Duration::from_secs(3));
        }
        self.screenshot_logic(&ctx);
    }

    fn on_exit(&mut self) {
        // a start from now on waits for this process to end (and then reads what is saved here)
        if let Some(i) = &self.instance {
            i.closing();
        }
        self.store.save();
        if self.session_enabled {
            if self.store.restore_tabs {
                self.save_session(true, 0.0);
            } else {
                crate::session::clear();
            }
        }
    }
}

// ------------------------------------------------------------------------------------ helpers
