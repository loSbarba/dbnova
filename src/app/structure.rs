//! Gestione della struttura: the structure items of the navigator's menus (and of the toolbar's
//! "Struttura" button), the table editor tab, the small forms (rename, duplicate, new view,
//! MongoDB collections and indexes) and the one window that shows the SQL before it runs.

use super::*;
use crate::db::ddl::{self, ColumnDef, DdlPlan, Dialect, FkDef, IndexDef, MongoIndex, TableDef};
use crate::db::{DdlFail, DefFor};
use crate::i18n::{Lang, tr};

pub(super) const RO_REASON: &str = tn!("Connessione in sola lettura: le modifiche alla struttura sono disattivate");

/// Structure changes are possible on this kind of database (else: why not).
pub(super) fn unsupported(kind: DriverKind) -> Option<&'static str> {
    (kind == DriverKind::Csv).then(|| t!("Le cartelle di file CSV si aprono in sola lettura: la struttura non si può modificare da qui"))
}

// ------------------------------------------------------------------------------------- paths

/// The schema (PostgreSQL, SQL Server) or database (MySQL) holding the objects under `path`.
pub(super) fn container(kind: DriverKind, path: &[Seg]) -> String {
    match kind {
        DriverKind::Postgres | DriverKind::SqlServer => path
            .iter()
            .rev()
            .find(|s| s.kind == NodeKind::Schema)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| if kind == DriverKind::Postgres { "public".into() } else { "dbo".into() }),
        DriverKind::MySql => path.iter().rev().find(|s| s.kind == NodeKind::Database).map(|s| s.name.clone()).unwrap_or_default(),
        _ => String::new(),
    }
}

/// A table (or view) known by name only: enough to rename, empty or drop it.
pub(super) fn holder(kind: DriverKind, path: &[Seg], name: &str) -> TableDef {
    let c = container(kind, path);
    TableDef {
        schema: if matches!(kind, DriverKind::Postgres | DriverKind::SqlServer) { c.clone() } else { String::new() },
        db: if kind == DriverKind::MySql { c } else { String::new() },
        name: name.to_string(),
        ..Default::default()
    }
}

/// `path` cut back to the database or schema that holds it (SQLite: nothing).
fn base_of(path: &[Seg]) -> Vec<Seg> {
    let mut p = path.to_vec();
    while p.last().is_some_and(|s| !matches!(s.kind, NodeKind::Database | NodeKind::Schema)) {
        p.pop();
    }
    p
}

/// The "tables" / "views" folder for objects under `path`, in `schema` when given.
pub(super) fn folder_path(kind: DriverKind, path: &[Seg], folder: &str, schema: Option<&str>) -> Vec<Seg> {
    let mut p = base_of(path);
    if matches!(kind, DriverKind::Postgres | DriverKind::SqlServer) {
        let s = schema.map(str::to_string).unwrap_or_else(|| container(kind, path));
        if p.last().map(|x| x.kind) == Some(NodeKind::Schema) {
            p.pop();
        }
        p.push(Seg::new(NodeKind::Schema, s));
    }
    p.push(Seg::new(NodeKind::Folder, folder));
    p
}

/// The MongoDB database of a path.
fn mongo_db(path: &[Seg]) -> String {
    path.iter().find(|s| s.kind == NodeKind::Database).map(|s| s.name.clone()).unwrap_or_default()
}

fn mongo_coll(path: &[Seg]) -> String {
    path.iter().find(|s| s.kind == NodeKind::Collection).map(|s| s.name.clone()).unwrap_or_default()
}

/// "nome" → `nome` written for this database (dotted with its schema / database).
fn table_name(kind: DriverKind, t: &TableDef) -> String {
    ddl::qualified(&Dialect::new(kind), t, &t.name)
}

// ------------------------------------------------------------------------------------- templates

fn sample_value(c: &ColumnDef) -> String {
    let t = c.data_type.to_lowercase();
    let numeric = ["int", "dec", "num", "real", "float", "double", "money", "bit", "serial"].iter().any(|x| t.contains(x));
    if numeric { "0".into() } else { "''".into() }
}

/// INSERT with every column but the automatic ones, and a sample value for each.
pub(super) fn insert_template(kind: DriverKind, t: &TableDef) -> String {
    let cols: Vec<&ColumnDef> = t.columns.iter().filter(|c| !c.auto_inc).collect();
    let names = cols.iter().map(|c| db::quote_ident(kind, &c.name)).collect::<Vec<_>>().join(", ");
    let vals = cols.iter().map(|c| sample_value(c)).collect::<Vec<_>>().join(", ");
    format!("INSERT INTO {} ({names})\nVALUES ({vals});\n", table_name(kind, t))
}

/// UPDATE of the columns outside the key, WHERE on the key (or on every column without one).
pub(super) fn update_template(kind: DriverKind, t: &TableDef) -> String {
    let key: Vec<&ColumnDef> = t.columns.iter().filter(|c| c.pk).collect();
    let key = if key.is_empty() { t.columns.iter().collect() } else { key };
    let set = t.columns.iter().filter(|c| !c.pk).map(|c| format!("{} = {}", db::quote_ident(kind, &c.name), sample_value(c))).collect::<Vec<_>>();
    let set = if set.is_empty() { t.columns.iter().map(|c| format!("{} = {}", db::quote_ident(kind, &c.name), sample_value(c))).collect() } else { set };
    let wh = key.iter().map(|c| format!("{} = {}", db::quote_ident(kind, &c.name), sample_value(c))).collect::<Vec<_>>().join(" AND ");
    format!("UPDATE {}\nSET {}\nWHERE {wh};\n", table_name(kind, t), set.join(",\n    "))
}

/// A view's definition as an editable statement that replaces it. The text comes from the
/// server: never cut at a fixed byte (a character can be longer than one byte).
pub(super) fn view_edit_sql(d: &Dialect, path: &[Seg], name: &str, def: &str) -> String {
    let t = def.trim().trim_end_matches(';').trim();
    // comments before CREATE (SQL Server keeps them in the definition) stay in front of it
    let body = skip_leading_comments(t, matches!(d.kind, DriverKind::SqlServer | DriverKind::Postgres));
    let lead = &t[..t.len() - body.len()];
    let starts_create = body.get(..6).is_some_and(|h| h.eq_ignore_ascii_case("create")) && body[6..].starts_with(char::is_whitespace);
    match d.kind {
        // SQL Server keeps the whole CREATE VIEW: the same text with ALTER
        DriverKind::SqlServer if starts_create => format!("{lead}ALTER{};\n", &body[6..]),
        // SQLite keeps the CREATE VIEW too, and has no CREATE OR REPLACE
        DriverKind::Sqlite if starts_create => format!("DROP VIEW {};\n{t};\n", db::quote_ident(d.kind, name)),
        _ => ddl::replace_view_sql(d, &container(d.kind, path), name, t),
    }
}

/// The text after the comments and spaces it starts with (`nested`: /* */ inside /* */, as in
/// SQL Server and PostgreSQL). Empty when a comment never ends.
fn skip_leading_comments(mut s: &str, nested: bool) -> &str {
    loop {
        s = s.trim_start();
        if let Some(r) = s.strip_prefix("--") {
            s = r.split_once('\n').map_or("", |(_, rest)| rest);
        } else if s.starts_with("/*") {
            let (mut depth, mut i) = (0usize, 0);
            let b = s.as_bytes();
            loop {
                if i + 1 >= b.len() {
                    return "";
                }
                if b[i] == b'/' && b[i + 1] == b'*' && (nested || depth == 0) {
                    depth += 1;
                    i += 2;
                } else if b[i] == b'*' && b[i + 1] == b'/' {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            // i is just after "*/": a character boundary
            s = &s[i..];
        } else {
            return s;
        }
    }
}

// ------------------------------------------------------------------------------------- state

/// The window with the SQL (or MongoDB commands) of one change, before it runs.
pub(super) struct Preview {
    pub conn: u64,
    pub kind: DriverKind,
    /// what it does: the button, the warnings and the log line come from here
    pub change: Change,
    /// only shown: nothing is decided from its words
    pub title: String,
    pub plan: DdlPlan,
    /// where it runs (moves to that database first)
    pub path: Vec<Seg>,
    /// navigator nodes to load again afterwards
    pub refresh: Vec<Vec<Seg>>,
    /// the table / collection it changes: its tabs are reloaded (or closed when it goes away)
    pub object: Option<Vec<Seg>>,
    pub drops: bool,
    /// renamed: the tabs on the old path move to the new one
    pub renamed: Option<Vec<Seg>>,
    pub typed: String,
    /// the table editor tab that asked (reloaded after)
    pub editor_tab: Option<u64>,
    /// after it: the table the editor shows from now on
    pub editor_path: Option<Vec<Seg>>,
    pub run: Option<u64>,
    pub started: Option<Instant>,
    pub cancel_asked: bool,
    pub failed: Option<DdlFail>,
    /// the connection's environment as shown ("Produzione"…): decisions use `prod`
    pub env: Option<&'static str>,
    pub prod: bool,
    pub color: Option<Color32>,
    pub conn_name: String,
}

/// The kind of object a change is about.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Obj {
    Table,
    View,
    Schema,
    Database,
    Collection,
    Index,
}

/// What a change does, with the names of the objects (as they are in the database).
#[derive(Clone, PartialEq, Debug)]
pub(super) enum Change {
    Drop(Obj, String),
    /// all the rows / documents of a table or collection
    Empty(Obj, String),
    Create(Obj, String),
    /// a MongoDB index on this collection
    CreateIndex(String),
    Rename(String, String),
    Duplicate(String, String),
    /// the changes made to this table in its editor
    Alter(String),
}

impl Change {
    /// The line for the log: always in Italian with the names in «», whatever the app's
    /// language, because "Copia diagnostica" finds the names to hide from these words
    /// (`diagnostics::Anon::quoted_names`).
    pub fn log(&self) -> String {
        self.title_in(Lang::It)
    }

    /// The title of the window.
    pub fn title(&self) -> String {
        self.title_in(crate::i18n::lang())
    }

    fn title_in(&self, l: Lang) -> String {
        match self {
            Change::Drop(o, n) => match o {
                Obj::Table => tf_in!(l, "Eliminare la tabella «{nome}»?", nome = n),
                Obj::View => tf_in!(l, "Eliminare la vista «{nome}»?", nome = n),
                Obj::Schema => tf_in!(l, "Eliminare lo schema «{nome}»?", nome = n),
                Obj::Database => tf_in!(l, "Eliminare il database «{nome}»?", nome = n),
                Obj::Collection => tf_in!(l, "Eliminare la raccolta «{nome}»?", nome = n),
                Obj::Index => tf_in!(l, "Eliminare l'indice «{nome}»?", nome = n),
            },
            Change::Empty(Obj::Collection, n) => tf_in!(l, "Svuotare la raccolta «{nome}»?", nome = n),
            Change::Empty(_, n) => tf_in!(l, "Svuotare la tabella «{nome}»?", nome = n),
            Change::Create(o, n) => match o {
                Obj::Table => tf_in!(l, "Creare la tabella «{nome}»?", nome = n),
                Obj::View => tf_in!(l, "Creare la vista «{nome}»?", nome = n),
                Obj::Schema => tf_in!(l, "Creare lo schema «{nome}»?", nome = n),
                Obj::Database => tf_in!(l, "Creare il database «{nome}»?", nome = n),
                Obj::Collection => tf_in!(l, "Creare la raccolta «{nome}»?", nome = n),
                Obj::Index => tf_in!(l, "Creare l'indice «{nome}»?", nome = n),
            },
            Change::CreateIndex(n) => tf_in!(l, "Creare un indice su «{nome}»?", nome = n),
            Change::Rename(a, b) => tf_in!(l, "Rinominare «{da}» in «{a}»?", da = a, a = b),
            Change::Duplicate(a, b) => tf_in!(l, "Duplicare «{da}» in «{a}»?", da = a, a = b),
            Change::Alter(n) => tf_in!(l, "Applicare le modifiche a «{nome}»?", nome = n),
        }
    }

    /// Elimina / svuota: red button, and on a production connection this name must be typed.
    fn destroys(&self) -> Option<&str> {
        match self {
            Change::Drop(_, n) | Change::Empty(_, n) => Some(n),
            _ => None,
        }
    }
}

impl Preview {
    fn new(cfg: Option<&ConnectionConfig>, conn: u64, kind: DriverKind, change: Change, plan: DdlPlan, path: Vec<Seg>, refresh: Vec<Vec<Seg>>, object: Option<Vec<Seg>>) -> Preview {
        Preview {
            conn,
            kind,
            title: change.title(),
            change,
            plan,
            path,
            refresh,
            object,
            drops: false,
            renamed: None,
            typed: String::new(),
            editor_tab: None,
            editor_path: None,
            run: None,
            started: None,
            cancel_asked: false,
            failed: None,
            env: cfg.and_then(|c| c.environment_name()),
            prod: cfg.is_some_and(|c| c.is_production()),
            color: cfg.and_then(env_color),
            conn_name: cfg.map(|c| c.name.clone()).unwrap_or_default(),
        }
    }

    /// The name to type before going on: a change that deletes data, on production.
    fn name_to_type(&self) -> Option<&str> {
        self.change.destroys().filter(|_| self.prod)
    }

    /// On production: the change may lock the table for who is using it.
    fn warns_lock(&self) -> bool {
        self.prod && !self.kind.is_mongo() && !self.plan.stmts.is_empty() && !matches!(self.change, Change::Drop(..))
    }

    fn button(&self) -> &'static str {
        match self.change {
            _ if self.failed.is_some() => t!("Riprova"),
            Change::Drop(..) => t!("Elimina"),
            Change::Empty(..) => t!("Svuota"),
            _ => t!("Esegui"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum DlgOp {
    RenameTable,
    DuplicateTable,
    NewSchema,
    NewView,
    NewCollection,
    NewMongoDb,
    RenameCollection,
    DuplicateCollection,
    NewIndex,
}

/// The small forms that lead to a preview.
pub(super) struct Dlg {
    pub conn: u64,
    pub kind: DriverKind,
    pub op: DlgOp,
    /// the object (rename, duplicate, index) or the container (new …)
    pub path: Vec<Seg>,
    pub name: String,
    pub name2: String,
    pub flag: bool,
    pub text: String,
    pub def: Option<Result<(TableDef, Dialect), String>>,
    pub fields: Vec<(String, i32)>,
    pub unique: bool,
    pub sparse: bool,
    pub ttl: bool,
    pub ttl_secs: String,
}

impl Dlg {
    pub fn new(conn: u64, kind: DriverKind, op: DlgOp, path: Vec<Seg>) -> Dlg {
        Dlg {
            conn,
            kind,
            op,
            path,
            name: String::new(),
            name2: String::new(),
            flag: false,
            text: String::new(),
            def: None,
            fields: vec![(String::new(), 1)],
            unique: false,
            sparse: false,
            ttl: false,
            ttl_secs: "3600".into(),
        }
    }
}

/// The table editor of a Structure tab.
pub(super) struct Editor {
    pub kind: DriverKind,
    /// the table (or, for a new table, the database / schema / folder it goes in)
    pub path: Vec<Seg>,
    pub dialect: Dialect,
    pub orig: Option<TableDef>,
    pub cur: TableDef,
    pub loading: bool,
    pub error: Option<String>,
    pub section: u8,
}

impl Editor {
    pub fn is_new(&self) -> bool {
        self.orig.is_none()
    }
    pub fn dirty(&self) -> bool {
        match &self.orig {
            Some(o) => *o != self.cur,
            None => !self.cur.columns.is_empty() || !self.cur.name.is_empty(),
        }
    }
    pub fn plan(&self) -> DdlPlan {
        match &self.orig {
            Some(o) => ddl::alter_table(&self.dialect, o, &self.cur),
            None => ddl::create_table_plan(&self.dialect, &self.cur),
        }
    }
    /// How many things differ (for the tab's marker).
    pub fn changes(&self) -> usize {
        let Some(o) = &self.orig else { return self.cur.columns.len() };
        let mut n = self.cur.columns.iter().filter(|c| c.orig.as_ref().and_then(|on| o.columns.iter().find(|x| &x.name == on)).map(|x| !same_col(x, c)).unwrap_or(true)).count();
        n += o.columns.iter().filter(|x| !self.cur.columns.iter().any(|c| c.orig.as_deref() == Some(x.name.as_str()))).count();
        n += self.cur.indexes.iter().filter(|i| !o.indexes.contains(i)).count() + o.indexes.iter().filter(|i| !self.cur.indexes.contains(i)).count();
        n += self.cur.fks.iter().filter(|f| !o.fks.contains(f)).count() + o.fks.iter().filter(|f| !self.cur.fks.contains(f)).count();
        let opts = |t: &TableDef| (t.name.clone(), t.schema.clone(), t.engine.clone(), t.charset.clone(), t.collation.clone(), t.comment.clone());
        if opts(o) != opts(&self.cur) {
            n += 1;
        }
        if n == 0 && self.dirty() {
            n = 1; // only the order changed
        }
        n
    }
}

fn same_col(a: &ColumnDef, b: &ColumnDef) -> bool {
    a.name == b.name && a.data_type == b.data_type && a.not_null == b.not_null && a.default == b.default && a.pk == b.pk && a.auto_inc == b.auto_inc && a.comment == b.comment
}

/// "varchar(255)" → ("varchar", "255"); "numeric(10,2)" → ("numeric", "10,2").
fn split_type(t: &str) -> (String, String) {
    match t.split_once('(') {
        Some((b, rest)) if rest.trim_end().ends_with(')') => (b.trim().to_string(), rest.trim_end().trim_end_matches(')').to_string()),
        _ => (t.trim().to_string(), String::new()),
    }
}

fn join_type(base: &str, args: &str) -> String {
    if args.trim().is_empty() { base.trim().to_string() } else { format!("{}({})", base.trim(), args.trim()) }
}

const FK_RULES: &[(&str, &str)] = &[("", tn!("predefinito")), ("CASCADE", "CASCADE"), ("SET NULL", "SET NULL"), ("SET DEFAULT", "SET DEFAULT"), ("RESTRICT", "RESTRICT"), ("NO ACTION", "NO ACTION")];

/// A button that is disabled with the reason when `why` says so.
fn item(ui: &mut Ui, why: Option<&str>, label: &str, danger: bool, p: &Palette) -> bool {
    let text = if danger && why.is_none() { RichText::new(label).color(p.err) } else { RichText::new(label) };
    let r = ui.add_enabled(why.is_none(), egui::Button::new(text));
    let r = match why {
        Some(w) => r.on_disabled_hover_text(w),
        None => r,
    };
    r.clicked()
}

/// The title of a table editor's tab (None: a new table).
pub(super) fn tab_title(table: Option<&str>) -> String {
    match table {
        Some(name) => tf!("{nome} – struttura", nome = name),
        None => t!("Nuova tabella").into(),
    }
}

// ------------------------------------------------------------------------------------- App

impl App {
    /// The database's dialect, from the version the connection reported (newest when unknown).
    pub(super) fn dialect_of(&self, conn: u64, kind: DriverKind) -> Dialect {
        match self.live.get(&conn).map(|l| l.version.clone()).filter(|v| !v.is_empty()) {
            Some(v) => {
                let after = v.split_once(|c: char| c.is_ascii_digit()).map(|(a, _)| a.len()).unwrap_or(0);
                Dialect { kind, version: db::parse_version(&v[after..]), mariadb: v.to_lowercase().contains("mariadb") }
            }
            None => Dialect::new(kind),
        }
    }

    /// Why structure changes are off for this connection, if they are.
    pub(super) fn structure_off(&self, conn: u64, kind: DriverKind) -> Option<&'static str> {
        if self.conn(conn).map(|c| c.read_only).unwrap_or(false) {
            return Some(tr(RO_REASON));
        }
        unsupported(kind)
    }

    /// Opens the preview of a change (the only confirmation it gets).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn open_preview(&mut self, conn: u64, kind: DriverKind, change: Change, plan: DdlPlan, path: Vec<Seg>, refresh: Vec<Vec<Seg>>, object: Option<Vec<Seg>>) {
        self.ddl_preview = Some(Preview::new(self.conn(conn), conn, kind, change, plan, path, refresh, object));
    }

    /// Opens a table editor tab: on a table (`new` false) or for a new table under `path`.
    pub(super) fn open_table_editor(&mut self, ctx: &egui::Context, conn: u64, kind: DriverKind, path: Vec<Seg>, new: bool) {
        if !new {
            if let Some(i) = self.tabs.iter().position(|t| t.conn == Some(conn) && matches!(&t.kind, TabKind::Structure { path: p } if *p == path)) {
                self.active_tab = i;
                return;
            }
        }
        let name = path.last().map(|s| s.name.clone()).unwrap_or_default();
        let title = tab_title((!new).then_some(name.as_str()));
        let dialect = self.dialect_of(conn, kind);
        let mut cur = holder(kind, &path, "");
        if new {
            let id = ColumnDef { name: "id".into(), data_type: if kind == DriverKind::Sqlite { "INTEGER".into() } else { "integer".into() }, pk: true, not_null: true, auto_inc: true, ..Default::default() };
            cur.columns.push(id);
            if kind == DriverKind::MySql {
                cur.engine = "InnoDB".into();
                cur.charset = "utf8mb4".into();
            }
        }
        let idx = self.new_tab(title, Some(conn), TabKind::Structure { path: path.clone() }, String::new());
        let tab_id = self.tabs[idx].id;
        self.tabs[idx].editor = Some(Box::new(Editor { kind, path: path.clone(), dialect, orig: None, cur, loading: !new, error: None, section: 0 }));
        if !new {
            self.send(ctx, conn, Job::TableDef { purpose: DefFor::Editor(tab_id), path });
        }
    }

    /// The structure items of a navigator node's menu (also the toolbar's "Struttura" menu).
    /// `node` is the node's own path.
    pub(super) fn structure_items(&mut self, ui: &mut Ui, ctx: &egui::Context, conn: u64, kind: DriverKind, node: &[Seg]) {
        let p = self.p;
        let Some(seg) = node.last().cloned() else { return };
        let parent = &node[..node.len() - 1];
        let off = self.structure_off(conn, kind);
        let mongo = kind.is_mongo();
        let mut shown = false;
        match (seg.kind, mongo) {
            (NodeKind::Database, false) => {
                let schema_why = match kind {
                    DriverKind::MySql => Some(t!("In MySQL e MariaDB database e schema sono la stessa cosa: crea un nuovo database")),
                    DriverKind::Sqlite => Some(t!("SQLite non ha schemi")),
                    _ => off,
                };
                if item(ui, schema_why.or(off), t!("Nuovo schema…"), false, &p) {
                    self.struct_dlg = Some(Dlg::new(conn, kind, DlgOp::NewSchema, node.to_vec()));
                    ui.close();
                }
                if item(ui, off, t!("Nuova tabella…"), false, &p) {
                    self.open_table_editor(ctx, conn, kind, folder_path(kind, node, "tables", None), true);
                    ui.close();
                }
                if item(ui, off, t!("Elimina database…"), true, &p) {
                    self.ask_delete(conn, kind, node.to_vec());
                    ui.close();
                }
                shown = true;
            }
            (NodeKind::Schema, false) => {
                if item(ui, off, t!("Nuova tabella…"), false, &p) {
                    self.open_table_editor(ctx, conn, kind, folder_path(kind, node, "tables", None), true);
                    ui.close();
                }
                if item(ui, off, t!("Nuova vista…"), false, &p) {
                    self.open_new_view(conn, kind, folder_path(kind, node, "views", None));
                    ui.close();
                }
                if item(ui, off, t!("Elimina schema…"), true, &p) {
                    self.ask_delete(conn, kind, node.to_vec());
                    ui.close();
                }
                shown = true;
            }
            (NodeKind::Folder, false) if seg.name == "tables" => {
                if item(ui, off, t!("Nuova tabella…"), false, &p) {
                    self.open_table_editor(ctx, conn, kind, node.to_vec(), true);
                    ui.close();
                }
                shown = true;
            }
            (NodeKind::Folder, false) if seg.name == "views" => {
                if item(ui, off, t!("Nuova vista…"), false, &p) {
                    self.open_new_view(conn, kind, node.to_vec());
                    ui.close();
                }
                shown = true;
            }
            (NodeKind::Table, false) => {
                if ui.button(t!("Modifica struttura")).clicked() {
                    self.open_table_editor(ctx, conn, kind, node.to_vec(), false);
                    ui.close();
                }
                if item(ui, off, t!("Rinomina…"), false, &p) {
                    let mut d = Dlg::new(conn, kind, DlgOp::RenameTable, node.to_vec());
                    d.name = seg.name.clone();
                    self.struct_dlg = Some(d);
                    ui.close();
                }
                if item(ui, off, t!("Duplica struttura…"), false, &p) {
                    let mut d = Dlg::new(conn, kind, DlgOp::DuplicateTable, node.to_vec());
                    d.name = tf!("{nome}_copia", nome = seg.name);
                    self.struct_dlg = Some(d);
                    self.send(ctx, conn, Job::TableDef { purpose: DefFor::Duplicate, path: node.to_vec() });
                    ui.close();
                }
                if item(ui, off, t!("Svuota…"), true, &p) {
                    self.ask_truncate(conn, kind, node.to_vec());
                    ui.close();
                }
                if item(ui, off, t!("Elimina…"), true, &p) {
                    self.ask_delete(conn, kind, node.to_vec());
                    ui.close();
                }
                ui.separator();
                if ui.button(t!("Copia SQL di creazione")).clicked() {
                    self.send(ctx, conn, Job::TableDef { purpose: DefFor::CopySql, path: node.to_vec() });
                    ui.close();
                }
                ui.menu_button(t!("Genera nell'editor"), |ui| {
                    if ui.button("SELECT").clicked() {
                        let text = generate_select(kind, node);
                        self.new_tab(format!("{} – SELECT", seg.name), Some(conn), TabKind::Script, text);
                        ui.close();
                    }
                    if ui.button("INSERT").clicked() {
                        self.send(ctx, conn, Job::TableDef { purpose: DefFor::Insert, path: node.to_vec() });
                        ui.close();
                    }
                    if ui.button("UPDATE").clicked() {
                        self.send(ctx, conn, Job::TableDef { purpose: DefFor::Update, path: node.to_vec() });
                        ui.close();
                    }
                });
                shown = true;
            }
            (NodeKind::View, false) => {
                if item(ui, off, t!("Modifica vista"), false, &p) {
                    self.send(ctx, conn, Job::ViewSql { path: node.to_vec() });
                    ui.close();
                }
                if item(ui, off, t!("Nuova vista…"), false, &p) {
                    self.open_new_view(conn, kind, parent.to_vec());
                    ui.close();
                }
                if item(ui, off, t!("Elimina vista…"), true, &p) {
                    self.ask_delete(conn, kind, node.to_vec());
                    ui.close();
                }
                shown = true;
            }
            (NodeKind::Database, true) => {
                if item(ui, off, t!("Nuova raccolta…"), false, &p) {
                    self.struct_dlg = Some(Dlg::new(conn, kind, DlgOp::NewCollection, node.to_vec()));
                    ui.close();
                }
                if item(ui, off, t!("Nuovo database…"), false, &p) {
                    let mut d = Dlg::new(conn, kind, DlgOp::NewMongoDb, vec![]);
                    d.name2 = t!("dati").into();
                    self.struct_dlg = Some(d);
                    ui.close();
                }
                if item(ui, off, t!("Elimina database…"), true, &p) {
                    self.ask_delete(conn, kind, node.to_vec());
                    ui.close();
                }
                shown = true;
            }
            (NodeKind::Collection, true) => {
                if item(ui, off, t!("Rinomina…"), false, &p) {
                    let mut d = Dlg::new(conn, kind, DlgOp::RenameCollection, node.to_vec());
                    d.name = seg.name.clone();
                    self.struct_dlg = Some(d);
                    ui.close();
                }
                if item(ui, off, t!("Duplica…"), false, &p) {
                    let mut d = Dlg::new(conn, kind, DlgOp::DuplicateCollection, node.to_vec());
                    d.name = tf!("{nome}_copia", nome = seg.name);
                    d.flag = true;
                    self.struct_dlg = Some(d);
                    ui.close();
                }
                if item(ui, off, t!("Nuovo indice…"), false, &p) {
                    self.struct_dlg = Some(Dlg::new(conn, kind, DlgOp::NewIndex, node.to_vec()));
                    ui.close();
                }
                if item(ui, off, t!("Svuota…"), true, &p) {
                    self.ask_truncate(conn, kind, node.to_vec());
                    ui.close();
                }
                if item(ui, off, t!("Elimina…"), true, &p) {
                    self.ask_delete(conn, kind, node.to_vec());
                    ui.close();
                }
                shown = true;
            }
            (NodeKind::Folder, true) if seg.name == "indexes" => {
                if item(ui, off, t!("Nuovo indice…"), false, &p) {
                    self.struct_dlg = Some(Dlg::new(conn, kind, DlgOp::NewIndex, parent.to_vec()));
                    ui.close();
                }
                shown = true;
            }
            (NodeKind::Index, true) => {
                let why = if seg.name == "_id_" { Some(t!("L'indice _id_ è obbligatorio in MongoDB e non si può eliminare")) } else { off };
                if item(ui, why, t!("Elimina indice…"), true, &p) {
                    self.ask_delete(conn, kind, node.to_vec());
                    ui.close();
                }
                shown = true;
            }
            _ => {}
        }
        if shown {
            ui.separator();
        }
    }

    pub(super) fn open_new_view(&mut self, conn: u64, kind: DriverKind, folder: Vec<Seg>) {
        let mut d = Dlg::new(conn, kind, DlgOp::NewView, folder);
        // the query of the SQL editor open on this connection (its selection, if any)
        let t = self.tabs.get(self.active_tab).filter(|t| t.conn == Some(conn) && matches!(t.kind, TabKind::Script));
        d.text = match t {
            Some(t) => match t.selection {
                Some((a, b)) if a != b => t.text.chars().skip(a.min(b)).take(a.max(b) - a.min(b)).collect(),
                _ => t.text.clone(),
            },
            None => String::new(),
        };
        if d.text.trim().is_empty() {
            d.text = "SELECT\n    \nFROM ".into();
        }
        self.struct_dlg = Some(d);
    }

    /// "Elimina": the preview of dropping the object at `path` (the Delete key does the same).
    pub(super) fn ask_delete(&mut self, conn: u64, kind: DriverKind, path: Vec<Seg>) {
        if self.structure_off(conn, kind).is_some() {
            return;
        }
        let Some(seg) = path.last().cloned() else { return };
        let parent = path[..path.len() - 1].to_vec();
        let d = self.dialect_of(conn, kind);
        let n = seg.name.clone();
        let (what, plan, refresh, run_path) = match (seg.kind, kind.is_mongo()) {
            (NodeKind::Table, false) => (Obj::Table, ddl::drop_table(&d, &holder(kind, &path, &n)), parent.clone(), path.clone()),
            (NodeKind::View, false) => (Obj::View, ddl::drop_view(&d, &container(kind, &path), &n), parent.clone(), path.clone()),
            (NodeKind::Schema, false) => (Obj::Schema, ddl::drop_schema(&d, &n), parent.clone(), parent.clone()),
            (NodeKind::Database, false) => (Obj::Database, ddl::drop_database(&d, &n), parent.clone(), parent.clone()),
            (NodeKind::Database, true) => (Obj::Database, ddl::mongo_drop_database(&n), vec![], vec![]),
            (NodeKind::Collection, true) => (Obj::Collection, ddl::mongo_drop_collection(&mongo_db(&path), &n), parent.clone(), path.clone()),
            (NodeKind::Index, true) if n != "_id_" => (Obj::Index, ddl::mongo_drop_index(&mongo_db(&path), &mongo_coll(&path), &n), parent.clone(), path.clone()),
            _ => return,
        };
        let object = (seg.kind != NodeKind::Index).then(|| path.clone());
        self.open_preview(conn, kind, Change::Drop(what, n), plan, run_path, vec![refresh], object);
        if let Some(pv) = &mut self.ddl_preview {
            pv.drops = seg.kind != NodeKind::Index;
            if seg.kind == NodeKind::Index {
                pv.object = Some(parent[..parent.len().saturating_sub(1)].to_vec());
            }
        }
    }

    pub(super) fn ask_truncate(&mut self, conn: u64, kind: DriverKind, path: Vec<Seg>) {
        let Some(seg) = path.last().cloned() else { return };
        let parent = path[..path.len() - 1].to_vec();
        let (what, plan) = if kind.is_mongo() {
            (Obj::Collection, ddl::mongo_empty_collection(&mongo_db(&path), &seg.name))
        } else {
            let d = self.dialect_of(conn, kind);
            (Obj::Table, ddl::truncate_table(&d, &holder(kind, &path, &seg.name)))
        };
        self.open_preview(conn, kind, Change::Empty(what, seg.name), plan, path.clone(), vec![parent], Some(path));
    }

    /// The Delete key on the navigator: asks to delete the selected connection, or drops the
    /// selected object (after the preview).
    pub(super) fn delete_selected(&mut self) {
        let Some((conn, path)) = self.selected.clone() else { return };
        let Some(kind) = self.conn(conn).map(|c| c.kind) else { return };
        match canc_on(&path) {
            CancOn::Connection => self.confirm_delete = Some(conn),
            CancOn::Object => self.ask_delete(conn, kind, path),
            CancOn::Nothing => {}
        }
    }

    /// Replies about structure: a table read for something, a view's text, a change done.
    pub(super) fn structure_reply(&mut self, ctx: &egui::Context, r: Reply) {
        match r {
            Reply::TableDef { conn, purpose, path, result } => match purpose {
                DefFor::Editor(tab) => {
                    let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab) else { return };
                    let Some(ed) = t.editor.as_mut() else { return };
                    ed.loading = false;
                    match result {
                        Ok((def, d)) => {
                            ed.dialect = d;
                            ed.cur = def.clone();
                            ed.orig = Some(def);
                            ed.error = None;
                            ed.path = path.clone();
                            t.kind = TabKind::Structure { path };
                            t.title = tab_title(Some(&ed.cur.name));
                            if self.demo_struct.is_some() {
                                self.demo_editor(tab);
                            }
                        }
                        Err(e) => ed.error = Some(e),
                    }
                }
                DefFor::CopySql => match result {
                    Ok((def, d)) => {
                        let sql = ddl::create_table(&d, &def).iter().map(|s| format!("{s};")).collect::<Vec<_>>().join("\n\n");
                        ctx.copy_text(sql);
                        self.toast(ctx, tf!("SQL di creazione di «{nome}» copiato", nome = def.name), true);
                    }
                    Err(e) => self.toast(ctx, tf!("Struttura non letta: {errore}", errore = db::split_details(&e).0), false),
                },
                DefFor::Insert | DefFor::Update => match result {
                    Ok((def, _)) => {
                        let kind = self.conn(conn).map(|c| c.kind).unwrap_or_default();
                        let (what, text) = if purpose == DefFor::Insert { ("INSERT", insert_template(kind, &def)) } else { ("UPDATE", update_template(kind, &def)) };
                        self.new_tab(format!("{} – {what}", def.name), Some(conn), TabKind::Script, text);
                    }
                    Err(e) => self.toast(ctx, tf!("Struttura non letta: {errore}", errore = db::split_details(&e).0), false),
                },
                DefFor::Duplicate => {
                    if let Some(d) = self.struct_dlg.as_mut().filter(|d| d.conn == conn && d.op == DlgOp::DuplicateTable && d.path == path) {
                        d.def = Some(result);
                    }
                }
            },
            Reply::ViewSql { conn, path, result } => match result {
                Ok((text, d)) => {
                    let name = path.last().map(|s| s.name.clone()).unwrap_or_default();
                    let sql = view_edit_sql(&d, &path, &name, &text);
                    self.new_tab(tf!("{nome} – modifica vista", nome = name), Some(conn), TabKind::Script, format!("{}\n{sql}", t!("-- Modifica la query della vista ed esegui lo script (Alt+X)")));
                }
                Err(e) => self.toast(ctx, tf!("Definizione della vista non letta: {errore}", errore = db::split_details(&e).0), false),
            },
            Reply::DdlDone { conn, run, result } => {
                let Some(pv) = self.ddl_preview.as_mut() else { return };
                if pv.conn != conn || pv.run != Some(run) {
                    return;
                }
                pv.run = None;
                pv.started = None;
                match result {
                    Ok(n) => {
                        let Some(pv) = self.ddl_preview.take() else { return };
                        let done = match (pv.kind.is_mongo(), n) {
                            (true, 1) => t!("Fatto: 1 comando eseguito").to_string(),
                            (true, _) => tf!("Fatto: {n} comandi eseguiti", n = n),
                            (false, 1) => t!("Fatto: 1 istruzione eseguita").to_string(),
                            (false, _) => tf!("Fatto: {n} istruzioni eseguite", n = n),
                        };
                        self.toast(ctx, done, true);
                        self.after_ddl(ctx, &pv, true);
                    }
                    Err(f) => {
                        let partial = f.applied > 0 && !f.rolled_back;
                        pv.failed = Some(f);
                        if partial {
                            // what was done stays done: the navigator shows it
                            let pv2 = Preview { editor_tab: None, ..clone_for_refresh(pv) };
                            self.after_ddl(ctx, &pv2, false);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// Navigator, tabs and suggestions after a change.
    fn after_ddl(&mut self, ctx: &egui::Context, pv: &Preview, ok: bool) {
        let conn = pv.conn;
        for r in &pv.refresh {
            if r.is_empty() || self.tree.contains_key(&(conn, path_key(r))) {
                self.refresh_node(ctx, conn, r.clone());
            }
        }
        if let Some(obj) = &pv.object {
            if pv.drops && ok {
                let gone = |p: &[Seg]| p.len() >= obj.len() && p[..obj.len()] == obj[..];
                self.tabs.retain(|t| {
                    !(t.conn == Some(conn)
                        && match &t.kind {
                            TabKind::Data { path } | TabKind::Structure { path } => gone(path),
                            TabKind::Script => false,
                        })
                });
                self.active_tab = self.active_tab.min(self.tabs.len().saturating_sub(1));
                if self.selected.as_ref().is_some_and(|(c, p)| *c == conn && gone(p)) {
                    self.selected = None;
                    self.details = None;
                }
            } else if let (Some(newp), true) = (&pv.renamed, ok) {
                let new_name = newp.last().map(|s| s.name.clone()).unwrap_or_default();
                for t in self.tabs.iter_mut().filter(|t| t.conn == Some(conn)) {
                    if let TabKind::Data { path } = &mut t.kind {
                        if path == obj {
                            *path = newp.clone();
                            t.title = new_name.clone();
                        }
                    }
                }
            } else {
                let tabs: Vec<usize> = self.tabs.iter().enumerate().filter(|(_, t)| t.conn == Some(conn) && matches!(&t.kind, TabKind::Data { path } if path == obj)).map(|(i, _)| i).collect();
                for i in tabs {
                    self.tabs[i].meta = None;
                    self.reload_tab(ctx, i);
                }
            }
        }
        if let (Some(tab), true) = (pv.editor_tab, ok) {
            if let Some(i) = self.tabs.iter().position(|t| t.id == tab) {
                let path = pv.editor_path.clone().or_else(|| match &self.tabs[i].kind {
                    TabKind::Structure { path } => Some(path.clone()),
                    _ => None,
                });
                if let Some(path) = path {
                    self.tabs[i].kind = TabKind::Structure { path: path.clone() };
                    if let Some(ed) = self.tabs[i].editor.as_mut() {
                        ed.loading = true;
                        ed.path = path.clone();
                    }
                    self.send(ctx, conn, Job::TableDef { purpose: DefFor::Editor(tab), path });
                }
            }
        }
        self.send(ctx, conn, Job::Names);
    }

    /// Runs the change shown in the preview.
    fn run_preview(&mut self, ctx: &egui::Context) {
        let run = self.next_run;
        self.next_run += 1;
        let Some(pv) = self.ddl_preview.as_mut() else { return };
        pv.run = Some(run);
        pv.started = Some(Instant::now());
        pv.failed = None;
        pv.cancel_asked = false;
        let (conn, path, plan) = (pv.conn, pv.path.clone(), pv.plan.clone());
        crate::applog::write(&format!("Struttura: {} ({} istruzioni)", pv.change.log(), plan.stmts.len()));
        self.send(ctx, conn, Job::Ddl { run, path, plan });
    }

    fn cancel_preview(&mut self) {
        let Some(pv) = self.ddl_preview.as_mut() else { return };
        let Some(run) = pv.run else { return };
        pv.cancel_asked = true;
        let control = self.live.get(&pv.conn).and_then(|l| l.worker.as_ref()).map(|w| w.control.clone());
        if let Some(control) = control {
            std::thread::spawn(move || {
                if let Err(e) = control.cancel(run) {
                    crate::applog::write(&format!("Struttura: annullamento non riuscito ({e})"));
                }
            });
        }
    }

    /// The preview window and the small forms.
    pub(super) fn structure_dialogs(&mut self, ctx: &egui::Context) {
        self.preview_window(ctx);
        self.dlg_window(ctx);
        // closing a table editor with changes not saved
        if let Some(tab) = self.close_ask {
            let p = self.p;
            let mut close = false;
            let mut discard = false;
            egui::Modal::new(egui::Id::new("struct-close")).show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(RichText::new(t!("Chiudere senza salvare?")).font(semibold(17.0)));
                ui.add_space(4.0);
                ui.label(RichText::new(t!("Le modifiche alla struttura di questa tabella non sono state applicate e andranno perse.")).color(p.weak));
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new(t!("Chiudi senza salvare")).color(Color32::WHITE)).fill(p.err)).clicked() {
                        discard = true;
                    }
                    if ui.button(t!("Continua a modificare")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        close = true;
                    }
                });
            });
            if discard {
                if let Some(i) = self.tabs.iter().position(|t| t.id == tab) {
                    self.tabs.remove(i);
                    if self.active_tab >= i && self.active_tab > 0 {
                        self.active_tab -= 1;
                    }
                }
                self.close_ask = None;
            } else if close {
                self.close_ask = None;
            }
        }
    }

    fn preview_window(&mut self, ctx: &egui::Context) {
        let p = self.p;
        let Some(pv) = self.ddl_preview.as_mut() else { return };
        let mut go = false;
        let mut to_editor = false;
        let mut close = false;
        let mut cancel = false;
        let running = pv.run.is_some();
        if running {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        let mongo = pv.kind.is_mongo();
        let script = pv.plan.script_for(pv.kind);
        egui::Modal::new(egui::Id::new("ddl-preview")).show(ctx, |ui| {
            ui.set_width(660.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(&pv.title).font(semibold(17.0)));
                if let Some(col) = pv.color {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        env_pill(ui, col, &pv.env.map(|e| format!("{} · {}", e.to_uppercase(), pv.conn_name)).unwrap_or_else(|| pv.conn_name.clone()));
                    });
                }
            });
            ui.label(RichText::new(if mongo { t!("Questi comandi verranno eseguiti:") } else { t!("Questo SQL verrà eseguito:") }).color(p.weak));
            ui.add_space(4.0);
            egui::Frame::new().fill(p.surface2).corner_radius(CornerRadius::same(6)).inner_margin(Margin::same(8)).show(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("ddl-sql").max_height(240.0).show(ui, |ui| {
                    let mut s = script.as_str();
                    ui.add(egui::TextEdit::multiline(&mut s).code_editor().desired_width(f32::INFINITY).desired_rows(3).frame(egui::Frame::NONE));
                });
            });
            ui.add_space(6.0);
            for e in &pv.plan.errors {
                ui.add(egui::Label::new(RichText::new(format!("⛔ {e}")).color(p.err)).wrap());
            }
            if !pv.plan.warnings.is_empty() {
                ui.label(RichText::new(t!("⚠ Attenzione: alcuni dati potrebbero andare persi")).color(p.err).strong());
                for w in &pv.plan.warnings {
                    ui.add(egui::Label::new(RichText::new(format!("•  {w}")).color(p.err)).wrap());
                }
            }
            if pv.warns_lock() {
                ui.add(egui::Label::new(RichText::new(t!("⚠ Connessione di produzione: le modifiche di struttura possono bloccare la tabella per chi la sta usando finché non sono finite.")).color(p.folder)).wrap());
            }
            for n in &pv.plan.notes {
                ui.add(egui::Label::new(RichText::new(format!("ℹ {n}")).color(p.weak)).wrap());
            }
            let tx = if mongo {
                t!("MongoDB esegue i comandi uno alla volta.")
            } else if pv.plan.admin {
                t!("Viene eseguito da solo, fuori da una transazione.")
            } else if pv.plan.transactional {
                t!("Tutto in una transazione: se un'istruzione fallisce non cambia nulla.")
            } else {
                t!("Le istruzioni sono confermate una alla volta: se una fallisce, quelle prima restano applicate.")
            };
            ui.label(RichText::new(tx).small().color(p.weak));
            if let Some(f) = &pv.failed {
                ui.add_space(6.0);
                egui::Frame::new().stroke(Stroke::new(1.0, p.err)).corner_radius(CornerRadius::same(6)).inner_margin(Margin::same(8)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(t!("Operazione non riuscita")).color(p.err).strong());
                    let (msg, details) = db::split_details(&f.error);
                    ui.add(egui::Label::new(RichText::new(msg).color(p.text)).wrap());
                    let done = if f.rolled_back || f.applied == 0 {
                        t!("Nessuna modifica è stata applicata.").to_string()
                    } else if f.applied == 1 {
                        t!("Applicata (e rimasta): la prima istruzione. Non applicate: questa e le successive.").to_string()
                    } else {
                        tf!("Applicate (e rimaste): le prime {n} istruzioni. Non applicate: questa e le successive.", n = f.applied)
                    };
                    ui.label(RichText::new(done).color(p.weak));
                    if !f.failed.is_empty() {
                        ui.label(RichText::new(tf!("Non riuscita: {istruzione}", istruzione = f.failed.chars().take(300).collect::<String>())).monospace().small().color(p.weak));
                    }
                    if let Some(d) = details {
                        egui::CollapsingHeader::new(RichText::new(t!("Dettagli")).small().color(p.weak)).id_salt("ddl-err").show(ui, |ui| {
                            ui.add(egui::Label::new(RichText::new(d).monospace().size(11.0).color(p.weak)).wrap().selectable(true));
                        });
                    }
                });
            }
            if let Some(name) = pv.name_to_type().map(str::to_string) {
                ui.add_space(6.0);
                ui.label(RichText::new(tf!("Connessione di produzione: per confermare scrivi il nome «{nome}»", nome = name)).color(p.err));
                ui.add_enabled(!running, egui::TextEdit::singleline(&mut pv.typed).desired_width(f32::INFINITY));
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if running {
                    ui.spinner();
                    let secs = pv.started.map(|s| s.elapsed().as_secs_f64()).unwrap_or(0.0);
                    ui.label(RichText::new(tf!("In esecuzione… {tempo}", tempo = elapsed_label(secs))).color(p.weak));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if running {
                        let safe = pv.plan.transactional && !mongo;
                        let r = ui.add_enabled(safe && !pv.cancel_asked, egui::Button::new(t!("Annulla")));
                        let r = r.on_disabled_hover_text(if pv.cancel_asked {
                            t!("Annullamento chiesto: si attende il server")
                        } else {
                            t!("Qui ogni istruzione è confermata subito: fermarla a metà lascerebbe la struttura a metà")
                        });
                        if r.clicked() {
                            cancel = true;
                        }
                        return;
                    }
                    let typed_ok = pv.name_to_type().is_none_or(|n| pv.typed.trim() == n);
                    let can = pv.plan.errors.is_empty() && !pv.plan.is_empty() && typed_ok;
                    let label = pv.button();
                    let fill = if pv.change.destroys().is_some() { p.err } else { p.accent };
                    if ui.add_enabled(can, egui::Button::new(RichText::new(label).color(Color32::WHITE)).fill(fill)).clicked() {
                        go = true;
                    }
                    if ui.add_enabled(!pv.plan.is_empty() && !pv.plan.admin, egui::Button::new(t!("Copia nell'editor"))).on_hover_text(t!("Apre questo script in un nuovo editor, senza eseguirlo")).clicked() {
                        to_editor = true;
                    }
                    if ui.button(if pv.failed.is_some() { t!("Chiudi") } else { t!("Annulla") }).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        close = true;
                    }
                });
            });
        });
        if cancel {
            self.cancel_preview();
        } else if go {
            self.run_preview(ctx);
        } else if to_editor {
            let Some(pv) = self.ddl_preview.take() else { return };
            let text = pv.plan.script_for(pv.kind);
            self.new_tab(format!("{} – SQL", pv.path.last().map(|s| s.name.clone()).unwrap_or_else(|| t!("struttura").into())), Some(pv.conn), TabKind::Script, format!("{text}\n"));
        } else if close {
            self.ddl_preview = None;
        }
    }

    fn dlg_window(&mut self, ctx: &egui::Context) {
        let p = self.p;
        let Some(dl) = self.struct_dlg.as_mut() else { return };
        let mut ok = false;
        let mut close = false;
        let (title, hint): (String, &str) = match dl.op {
            DlgOp::RenameTable => (tf!("Rinomina la tabella «{nome}»", nome = dl.path.last().map(|s| s.name.as_str()).unwrap_or("")), t!("Nuovo nome")),
            DlgOp::DuplicateTable => (tf!("Duplica la struttura di «{nome}»", nome = dl.path.last().map(|s| s.name.as_str()).unwrap_or("")), t!("Nome della nuova tabella")),
            DlgOp::NewSchema => (t!("Nuovo schema").into(), t!("Nome dello schema")),
            DlgOp::NewView => (t!("Nuova vista").into(), t!("Nome della vista")),
            DlgOp::NewCollection => (tf!("Nuova raccolta in «{nome}»", nome = mongo_db(&dl.path)), t!("Nome della raccolta")),
            DlgOp::NewMongoDb => (t!("Nuovo database MongoDB").into(), t!("Nome del database")),
            DlgOp::RenameCollection => (tf!("Rinomina la raccolta «{nome}»", nome = mongo_coll(&dl.path)), t!("Nuovo nome")),
            DlgOp::DuplicateCollection => (tf!("Duplica la raccolta «{nome}»", nome = mongo_coll(&dl.path)), t!("Nome della nuova raccolta")),
            DlgOp::NewIndex => (tf!("Nuovo indice su «{nome}»", nome = mongo_coll(&dl.path)), t!("Nome dell'indice (facoltativo)")),
        };
        let fields_hint: Vec<String> = self.names.get(&dl.conn).and_then(|n| n.mongo_fields.get(&mongo_coll(&dl.path)).cloned()).unwrap_or_default();
        egui::Modal::new(egui::Id::new("struct-dlg")).show(ctx, |ui| {
            ui.set_width(if dl.op == DlgOp::NewView { 600.0 } else { 460.0 });
            ui.label(RichText::new(&title).font(semibold(17.0)));
            ui.add_space(6.0);
            ui.label(RichText::new(hint).color(p.weak));
            let r = ui.add(egui::TextEdit::singleline(&mut dl.name).desired_width(f32::INFINITY));
            if ui.memory(|m| m.focused().is_none()) {
                r.request_focus();
            }
            match dl.op {
                DlgOp::DuplicateTable => {
                    ui.checkbox(&mut dl.flag, t!("Copia anche i dati"));
                    match &dl.def {
                        None => {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(RichText::new(t!("lettura della struttura…")).color(p.weak));
                            });
                        }
                        Some(Err(e)) => {
                            ui.label(RichText::new(db::split_details(e).0).color(p.err));
                        }
                        Some(Ok((t, _))) => {
                            ui.label(RichText::new(tf!("Colonne: {colonne}, indici: {indici}", colonne = t.columns.len(), indici = t.indexes.len())).small().color(p.weak));
                        }
                    }
                }
                DlgOp::DuplicateCollection => {
                    ui.checkbox(&mut dl.flag, t!("Copia anche i documenti"));
                }
                DlgOp::NewMongoDb => {
                    ui.label(RichText::new(t!("Prima raccolta (MongoDB crea il database insieme alla sua prima raccolta)")).color(p.weak));
                    ui.add(egui::TextEdit::singleline(&mut dl.name2).desired_width(f32::INFINITY));
                }
                DlgOp::NewView => {
                    ui.add_space(4.0);
                    ui.label(RichText::new(t!("Query della vista")).color(p.weak));
                    egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                        ui.add(egui::TextEdit::multiline(&mut dl.text).code_editor().desired_width(f32::INFINITY).desired_rows(8));
                    });
                }
                DlgOp::NewIndex => {
                    ui.add_space(4.0);
                    ui.label(RichText::new(t!("Campi, in ordine")).color(p.weak));
                    let mut remove = None;
                    let n = dl.fields.len();
                    for (i, (f, o)) in dl.fields.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(f).desired_width(220.0).hint_text(t!("campo")));
                            if !fields_hint.is_empty() {
                                ui.menu_button("▾", |ui| {
                                    egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                                        for h in &fields_hint {
                                            if ui.button(h).clicked() {
                                                *f = h.clone();
                                                ui.close();
                                            }
                                        }
                                    });
                                });
                            }
                            ui.selectable_value(o, 1, t!("1 crescente"));
                            ui.selectable_value(o, -1, t!("-1 decrescente"));
                            if n > 1 && ui.small_button("✕").on_hover_text(t!("Togli il campo")).clicked() {
                                remove = Some(i);
                            }
                        });
                    }
                    if let Some(i) = remove {
                        dl.fields.remove(i);
                    }
                    if ui.small_button(t!("+ Aggiungi campo")).clicked() {
                        dl.fields.push((String::new(), 1));
                    }
                    ui.add_space(4.0);
                    ui.checkbox(&mut dl.unique, t!("Unico: due documenti non possono avere gli stessi valori"));
                    ui.checkbox(&mut dl.sparse, t!("Sparso: ignora i documenti senza questi campi"));
                    ui.horizontal(|ui| {
                        ui.add_enabled(dl.fields.len() == 1, egui::Checkbox::new(&mut dl.ttl, t!("TTL: elimina i documenti dopo")))
                            .on_disabled_hover_text(t!("Un indice TTL ha un solo campo, di tipo data"));
                        ui.add_enabled(dl.ttl && dl.fields.len() == 1, egui::TextEdit::singleline(&mut dl.ttl_secs).desired_width(80.0));
                        ui.label(t!("secondi"));
                    });
                }
                _ => {}
            }
            ui.add_space(10.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let ready = match dl.op {
                    DlgOp::NewIndex => dl.fields.iter().all(|f| !f.0.trim().is_empty()),
                    DlgOp::DuplicateTable => !dl.name.trim().is_empty() && matches!(dl.def, Some(Ok(_))),
                    _ => !dl.name.trim().is_empty(),
                };
                if ui.add_enabled(ready, egui::Button::new(RichText::new(t!("Avanti…")).color(Color32::WHITE)).fill(p.accent)).on_hover_text(t!("Mostra i comandi prima di eseguirli")).clicked()
                    || (ready && ui.input(|i| i.key_pressed(Key::Enter)) && dl.op != DlgOp::NewView)
                {
                    ok = true;
                }
                if ui.button(t!("Annulla")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                    close = true;
                }
            });
        });
        if close {
            self.struct_dlg = None;
            return;
        }
        if !ok {
            return;
        }
        let Some(dl) = self.struct_dlg.take() else { return };
        let (conn, kind) = (dl.conn, dl.kind);
        let d = self.dialect_of(conn, kind);
        let name = dl.name.trim().to_string();
        let parent = dl.path[..dl.path.len().saturating_sub(1)].to_vec();
        let old = dl.path.last().map(|s| s.name.clone()).unwrap_or_default();
        match dl.op {
            DlgOp::RenameTable => {
                let plan = ddl::rename_table(&d, &holder(kind, &dl.path, &old), &name);
                self.open_preview(conn, kind, Change::Rename(old, name.clone()), plan, dl.path.clone(), vec![parent.clone()], Some(dl.path.clone()));
                let mut newp = dl.path.clone();
                if let Some(l) = newp.last_mut() {
                    l.name = name;
                }
                if let Some(pv) = &mut self.ddl_preview {
                    pv.renamed = Some(newp);
                }
            }
            DlgOp::DuplicateTable => {
                let Some(Ok((def, d))) = dl.def else { return };
                let plan = ddl::duplicate_table(&d, &def, &name, dl.flag);
                self.open_preview(conn, kind, Change::Duplicate(old, name), plan, dl.path.clone(), vec![parent], None);
            }
            DlgOp::NewSchema => {
                let plan = ddl::create_schema(&d, &name);
                self.open_preview(conn, kind, Change::Create(Obj::Schema, name), plan, dl.path.clone(), vec![dl.path.clone()], None);
            }
            DlgOp::NewView => {
                let plan = ddl::create_view(&d, &container(kind, &dl.path), &name, &dl.text);
                self.open_preview(conn, kind, Change::Create(Obj::View, name), plan, dl.path.clone(), vec![dl.path.clone()], None);
            }
            DlgOp::NewCollection => {
                let db_name = mongo_db(&dl.path);
                let plan = ddl::mongo_create_collection(&db_name, &name);
                self.open_preview(conn, kind, Change::Create(Obj::Collection, name), plan, dl.path.clone(), vec![dl.path.clone()], None);
            }
            DlgOp::NewMongoDb => {
                let plan = ddl::mongo_create_collection(&name, dl.name2.trim());
                self.open_preview(conn, kind, Change::Create(Obj::Database, name), plan, vec![], vec![vec![]], None);
            }
            DlgOp::RenameCollection => {
                let plan = ddl::mongo_rename_collection(&mongo_db(&dl.path), &old, &name);
                self.open_preview(conn, kind, Change::Rename(old, name.clone()), plan, dl.path.clone(), vec![parent], Some(dl.path.clone()));
                let mut newp = dl.path.clone();
                if let Some(l) = newp.last_mut() {
                    l.name = name;
                }
                if let Some(pv) = &mut self.ddl_preview {
                    pv.renamed = Some(newp);
                }
            }
            DlgOp::DuplicateCollection => {
                let plan = ddl::mongo_duplicate_collection(&mongo_db(&dl.path), &old, &name, dl.flag);
                self.open_preview(conn, kind, Change::Duplicate(old, name), plan, dl.path.clone(), vec![parent], None);
            }
            DlgOp::NewIndex => {
                let ix = MongoIndex {
                    name: name.clone(),
                    fields: dl.fields.iter().map(|(f, o)| (f.trim().to_string(), *o)).collect(),
                    unique: dl.unique,
                    sparse: dl.sparse,
                    ttl_secs: if dl.ttl && dl.fields.len() == 1 { dl.ttl_secs.trim().parse().ok().or(Some(0)) } else { None },
                };
                let coll = mongo_coll(&dl.path);
                let plan = ddl::mongo_create_index(&mongo_db(&dl.path), &coll, &ix);
                let mut folder = dl.path.clone();
                folder.push(Seg::new(NodeKind::Folder, "indexes"));
                self.open_preview(conn, kind, Change::CreateIndex(coll), plan, dl.path.clone(), vec![folder], Some(dl.path.clone()));
            }
        }
    }

    /// The table editor tab.
    pub(super) fn structure_tab(&mut self, ui: &mut Ui, idx: usize) {
        let p = self.p;
        let Some(tab) = self.tabs.get(idx) else { return };
        let Some(conn) = tab.conn else { return };
        let off = self.conn(conn).map(|c| c.kind).map(|k| self.structure_off(conn, k)).unwrap_or_else(|| Some(tr(RO_REASON)));
        let names = self.names.get(&conn).cloned().unwrap_or_default();
        let tab_id = tab.id;
        let mut save = false;
        let mut reload = false;
        let Some(ed) = self.tabs[idx].editor.as_mut() else { return };
        egui::Frame::new().inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
            if ed.loading {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(t!("lettura della struttura…")).color(p.weak));
                });
                return;
            }
            if let Some(e) = ed.error.clone() {
                let (msg, details) = db::split_details(&e);
                ui.label(RichText::new(format!("⚠ {msg}")).color(p.err));
                if let Some(d) = details {
                    egui::CollapsingHeader::new(t!("Dettagli")).id_salt(("ed-err", tab_id)).show(ui, |ui| {
                        ui.label(RichText::new(d).monospace().small());
                    });
                }
                if ui.button(t!("Riprova")).clicked() {
                    reload = true;
                }
                return;
            }
            editor_ui(ui, &p, ed, &names, off, &mut save, &mut reload);
        });
        let dirty = ed.dirty();
        self.tabs[idx].dirty = dirty;
        if reload {
            let Some(ed) = self.tabs[idx].editor.as_mut() else { return };
            if ed.is_new() {
                ed.cur.columns.clear();
                ed.cur.indexes.clear();
                ed.cur.fks.clear();
            } else {
                ed.loading = true;
                let path = ed.path.clone();
                let ctx = ui.ctx().clone();
                self.send(&ctx, conn, Job::TableDef { purpose: DefFor::Editor(tab_id), path });
            }
        }
        if save {
            self.editor_save(idx);
        }
    }

    /// "Salva…" of a table editor: the preview of its changes.
    pub(super) fn editor_save(&mut self, idx: usize) {
        let Some(tab) = self.tabs.get(idx) else { return };
        let (Some(conn), tab_id) = (tab.conn, tab.id) else { return };
        {
            let Some(ed) = tab.editor.as_ref() else { return };
            let plan = ed.plan();
            let kind = ed.kind;
            let name = ed.cur.name.clone();
            let new = ed.is_new();
            let folder = folder_path(kind, &ed.path, "tables", (!ed.cur.schema.is_empty()).then_some(ed.cur.schema.as_str()));
            let mut table = folder.clone();
            table.push(Seg::new(NodeKind::Table, name.clone()));
            let old_path = ed.path.clone();
            let change = if new { Change::Create(Obj::Table, name) } else { Change::Alter(ed.orig.as_ref().map(|o| o.name.clone()).unwrap_or_default()) };
            let run_path = if new { folder.clone() } else { old_path.clone() };
            self.open_preview(conn, kind, change, plan, run_path, vec![folder], (!new).then_some(old_path.clone()));
            if let Some(pv) = &mut self.ddl_preview {
                pv.editor_tab = Some(tab_id);
                pv.editor_path = Some(table.clone());
                if !new && table != old_path {
                    pv.renamed = Some(table);
                }
            }
        }
    }

    /// Test aid: a SQLite file with long table and column names ("long-diagram": the diagram of
    /// the middle table; "long-suggest": the suggestions of an editor on it; "long-grid": a
    /// table opened as it opens by default).
    fn long_names_demo(&mut self, ctx: &egui::Context, v: &str) {
        let file = std::env::temp_dir().join(format!("dbnova-nomi-lunghi-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let Ok(conn) = rusqlite::Connection::open(&file) else { return };
        let made = conn.execute_batch(
            "CREATE TABLE customer_purchase_order_header (
                 id bigint(20) PRIMARY KEY,
                 purchase_order_reference_code varchar(255) NOT NULL,
                 order_created_timestamp_with_timezone datetime,
                 placed_by_customer_account_email_address varchar(512));
             CREATE TABLE customer_purchase_order_line_item (
                 id bigint(20) PRIMARY KEY,
                 customer_purchase_order_header_id bigint(20) REFERENCES customer_purchase_order_header(id),
                 product_catalog_item_identifier varchar(1024),
                 product_human_readable_display_label varchar(1024),
                 is_required_for_order_fulfillment_completion tinyint(1));
             CREATE TABLE customer_purchase_order_line_item_attribute_value (
                 id bigint(20) PRIMARY KEY,
                 customer_purchase_order_line_item_id bigint(20) REFERENCES customer_purchase_order_line_item(id),
                 serialized_value_content_representation_in_canonical_json_format_for_external_systems varchar(1024),
                 value_type_discriminator varchar(64));
             CREATE TABLE warehouse_shipping_carrier_integration_provider_configuration (id bigint(20) PRIMARY KEY, provider_configuration_payload text);
             INSERT INTO customer_purchase_order_header VALUES (1, 'ORD-2024-000183', '2024-05-02 10:15:00', 'mario.rossi@example.com');
             INSERT INTO customer_purchase_order_line_item VALUES (1, 1, 'catalogo.sedia_ufficio_ergonomica', 'Sedia da ufficio ergonomica (nera)', 1),
                 (2, 1, 'catalogo.lampada_scrivania_led', 'Lampada da scrivania a LED', 0);
             INSERT INTO customer_purchase_order_line_item_attribute_value VALUES (1, 1, '{\"quantita\": 4}', 'numero'), (2, 2, '{\"consegna\": \"2024-06-01\"}', 'data');",
        );
        if let Err(e) = made {
            crate::applog::write(&format!("Demo nomi lunghi: {e}"));
            return;
        }
        drop(conn);
        let mut c = ConnectionConfig::for_driver(model::driver("sqlite"));
        c.id = self.store.next_id;
        self.store.next_id += 1;
        c.name = "Gestionale ordini".into();
        c.file_path = file.to_string_lossy().to_string();
        let id = c.id;
        self.store.connections.push(c);
        let tables = vec![Seg::new(NodeKind::Folder, "tables")];
        self.toggle_expand(ctx, id, vec![], Some(true));
        self.toggle_expand(ctx, id, tables.clone(), Some(true));
        let mut path = tables;
        match v {
            "long-suggest" => {
                self.selected = Some((id, vec![]));
                let text = "SELECT *\nFROM cus";
                let i = self.new_tab("<Gestionale ordini> Script-1".into(), Some(id), TabKind::Script, text.into());
                self.tabs[i].cursor = text.chars().count();
                self.ensure_worker(ctx, id);
                self.demo_suggest_long = true;
            }
            _ => {
                let t = if v == "long-grid" { "customer_purchase_order_line_item_attribute_value" } else { "customer_purchase_order_line_item" };
                // as if "Elenco" had been picked once before 0.7.1: SQL tables still open as a table
                self.store.sql_view = "elenco".into();
                path.push(Seg::new(NodeKind::Table, t));
                self.selected = Some((id, path.clone()));
                self.open_data(ctx, id, path);
                if v == "long-diagram" {
                    let i = self.tabs.len() - 1;
                    self.tabs[i].sub = DataView::Diagram;
                    // the whole diagram in view
                    self.show_right = false;
                    self.show_left = false;
                }
            }
        }
    }

    /// Test aid for screenshots ("struct-…" demos, "about").
    pub(super) fn struct_demo(&mut self, ctx: &egui::Context, v: &str) {
        if v == "about" {
            self.about_open = true;
            return;
        }
        if v.starts_with("long-") {
            self.long_names_demo(ctx, v);
            return;
        }
        // test aid: the connection window with a personalised environment
        if v == "env-wizard" {
            let mut w = Wizard::new();
            w.chosen = Some("sqlite");
            w.cfg = ConnectionConfig::for_driver(model::driver("sqlite"));
            w.cfg.file_path = crate::sample::ensure_sample().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
            w.cfg.name = "Analisi marketing".into();
            w.cfg.color = Some([124, 58, 237]);
            w.cfg.env_label = "QA".into();
            w.step = 2;
            self.wizard = Some(w);
            return;
        }
        // test aid: one connection per kind of environment, one TEST connected and one not
        if v == "env-list" {
            let Some(base) = self.store.connections.iter().find(|c| c.sample).cloned() else { return };
            let mut first_test = None;
            for (name, env, color, label) in [
                ("Vendite Europa", "prod", None, ""),
                ("Vendite – collaudo", "staging", None, ""),
                ("Prove locali", "dev", None, ""),
                ("Prove di Luca", "dev", None, ""), // i18n:ok, demo
                ("Analisi marketing", "", Some([124, 58, 237]), "QA"),
                ("Demo clienti", "", Some([250, 204, 21]), ""),
            ] {
                let mut c = base.clone();
                c.id = self.store.next_id;
                self.store.next_id += 1;
                c.name = name.into();
                c.environment = env.into();
                c.color = color;
                c.env_label = label.into();
                c.sample = false;
                if env == "dev" && first_test.is_none() {
                    first_test = Some(c.id);
                }
                self.store.connections.push(c);
            }
            // the sample (no environment) and the first TEST connection are connected, closed in the tree
            if let Some(n) = self.tree.get_mut(&(base.id, String::new())) {
                n.expanded = false;
            }
            self.show_files = false;
            if let Some(id) = first_test {
                self.ensure_worker(ctx, id);
                self.selected = Some((id, vec![]));
                self.new_tab("<Prove locali> Script-1".into(), Some(id), TabKind::Script, "SELECT * FROM albums;\n".into());
            }
            return;
        }
        if v == "struct-mongo-index" {
            let mut c = ConnectionConfig::for_driver(model::driver("mongodb"));
            c.id = self.store.next_id;
            self.store.next_id += 1;
            c.name = "Catalogo prodotti".into();
            let real = std::env::var("DBNOVA_DEMO_MONGO").ok();
            if let Some((h, port)) = real.as_deref().and_then(|a| a.rsplit_once(':')) {
                c.host = h.into();
                c.port = port.parse().unwrap_or(27017);
            } else {
                c.host = "catalogo.example.internal".into();
            }
            let id = c.id;
            self.store.connections.push(c);
            let db = Seg::new(NodeKind::Database, "catalogo");
            let coll = Seg::new(NodeKind::Collection, "prodotti");
            if real.is_some() {
                for p in [vec![], vec![db.clone()], vec![db.clone(), coll.clone()], vec![db.clone(), coll.clone(), Seg::new(NodeKind::Folder, "indexes")]] {
                    self.toggle_expand(ctx, id, p, Some(true));
                }
            }
            self.selected = Some((id, vec![db.clone(), coll.clone()]));
            let mut d = Dlg::new(id, DriverKind::MongoDb, DlgOp::NewIndex, vec![db, coll]);
            d.name = "per_categoria_e_prezzo".into();
            d.fields = vec![("categoria".into(), 1), ("prezzo".into(), -1)];
            d.sparse = true;
            self.struct_dlg = Some(d);
            return;
        }
        let Some(base) = self.store.connections.iter().find(|c| c.sample).cloned() else { return };
        let mut conn = base.id;
        if v == "struct-drop-prod" {
            let mut c = base.clone();
            c.id = self.store.next_id;
            self.store.next_id += 1;
            c.name = "Vendite Europa".into();
            c.environment = "prod".into();
            c.sample = false;
            conn = c.id;
            self.store.connections.push(c);
        }
        let tables = vec![Seg::new(NodeKind::Folder, "tables")];
        let mut albums = tables.clone();
        albums.push(Seg::new(NodeKind::Table, "albums"));
        let mut tracks = tables.clone();
        tracks.push(Seg::new(NodeKind::Table, "tracks"));
        self.toggle_expand(ctx, conn, vec![], Some(true));
        self.toggle_expand(ctx, conn, tables.clone(), Some(true));
        self.selected = Some((conn, albums.clone()));
        self.tree_active = true;
        self.demo_struct = Some(v.to_string());
        match v {
            "struct-menu" => self.demo_menu = Some(albums),
            "struct-drop-prod" => self.ask_delete(conn, DriverKind::Sqlite, albums),
            "struct-new" => self.open_table_editor(ctx, conn, DriverKind::Sqlite, tables, true),
            _ => {
                self.selected = Some((conn, tracks.clone()));
                self.open_table_editor(ctx, conn, DriverKind::Sqlite, tracks, false);
            }
        }
    }

    /// Demos: changes made in the editor as soon as the table is read.
    fn demo_editor(&mut self, tab: u64) {
        let Some(v) = self.demo_struct.take() else { return };
        let Some(idx) = self.tabs.iter().position(|t| t.id == tab) else { return };
        let Some(ed) = self.tabs[idx].editor.as_mut() else { return };
        if let Some(c) = ed.cur.columns.iter_mut().find(|c| c.name == "genre") {
            c.data_type = "VARCHAR(40)".into();
        }
        if v == "struct-preview" {
            ed.cur.columns.retain(|c| c.name != "milliseconds");
        }
        ed.cur.columns.push(ColumnDef { name: "valutazione".into(), data_type: "INTEGER".into(), not_null: true, default: "0".into(), ..Default::default() });
        ed.cur.indexes.push(IndexDef { name: "tracks_per_album".into(), columns: vec!["album_id".into(), "name".into()], ..Default::default() });
        ed.section = match v.as_str() {
            "struct-index" => 1,
            "struct-fk" => 2,
            "struct-sql" => 4,
            _ => 0,
        };
        if v == "struct-preview" {
            self.editor_save(idx);
        }
    }
}

/// A copy of what `after_ddl` needs, for refreshing after a partial failure.
fn clone_for_refresh(pv: &Preview) -> Preview {
    Preview {
        conn: pv.conn,
        kind: pv.kind,
        change: pv.change.clone(),
        title: pv.title.clone(),
        plan: DdlPlan::default(),
        path: pv.path.clone(),
        refresh: pv.refresh.clone(),
        object: pv.object.clone(),
        drops: false,
        renamed: None,
        typed: String::new(),
        editor_tab: None,
        editor_path: None,
        run: None,
        started: None,
        cancel_asked: false,
        failed: None,
        env: None,
        prod: pv.prod,
        color: None,
        conn_name: String::new(),
    }
}

/// Chips for an ordered list of column names, with ✕ and a menu to add one.
fn name_list(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug,list: &mut Vec<String>, choices: &[String], enabled: bool, p: &Palette) -> bool {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        let mut remove = None;
        for (i, n) in list.iter().enumerate() {
            egui::Frame::new().fill(p.accent_soft).corner_radius(CornerRadius::same(5)).inner_margin(Margin::symmetric(5, 1)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    ui.label(RichText::new(n).size(12.5));
                    if enabled && ui.add(egui::Button::new(RichText::new("✕").size(10.0)).frame(false)).on_hover_text(t!("Togli")).clicked() {
                        remove = Some(i);
                    }
                });
            });
        }
        if let Some(i) = remove {
            list.remove(i);
            changed = true;
        }
        if enabled {
            ui.push_id(id, |ui| {
                ui.menu_button("+", |ui| {
                    let mut any = false;
                    let free: Vec<&String> = choices.iter().filter(|c| !list.contains(c)).collect();
                    for c in free {
                        any = true;
                        if ui.button(c).clicked() {
                            list.push(c.clone());
                            changed = true;
                            ui.close();
                        }
                    }
                    if !any {
                        ui.label(RichText::new(t!("nessun'altra colonna")).color(p.weak));
                    }
                });
            });
        }
    });
    changed
}

/// The table editor: name, then Colonne / Indici / Chiavi esterne / Opzioni / SQL.
fn editor_ui(ui: &mut Ui, p: &Palette, ed: &mut Editor, names: &db::Names, off: Option<&str>, save: &mut bool, reload: &mut bool) {
    let editable = off.is_none();
    let kind = ed.kind;
    let d = ed.dialect;
    let orig = ed.orig.clone();
    // header: name and buttons (when the tab is narrow the buttons go on their own lines, so
    // nothing ends up outside the tab)
    let narrow = ui.available_width() < 700.0;
    let buttons = |ui: &mut Ui, ed: &mut Editor, save: &mut bool, reload: &mut bool| {
        let dirty = ed.dirty();
        let r = ui.add_enabled(editable && dirty, egui::Button::new(RichText::new(if ed.is_new() { t!("Crea tabella…") } else { t!("Salva…") }).color(Color32::WHITE)).fill(p.accent));
        let r = match off {
            Some(w) => r.on_disabled_hover_text(w),
            None => r.on_disabled_hover_text(t!("Nessuna modifica da salvare")).on_hover_text(t!("Mostra l'SQL prima di applicarlo")),
        };
        if r.clicked() {
            *save = true;
        }
        if ui.add_enabled(dirty, egui::Button::new(t!("Annulla modifiche"))).clicked() {
            match &orig {
                Some(o) => ed.cur = o.clone(),
                None => *reload = true,
            }
        }
        if !ed.is_new() && ui.button(t!("Ricarica")).on_hover_text(t!("Rilegge la struttura dal database")).clicked() {
            *reload = true;
        }
        if dirty {
            let pending = match ed.changes() {
                1 => t!("● 1 modifica in sospeso").to_string(),
                n => tf!("● {n} modifiche in sospeso", n = n),
            };
            ui.label(RichText::new(pending).color(p.folder));
        }
    };
    let full_w = ui.available_width();
    let row = |ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)| if narrow { ui.horizontal_wrapped(|ui| add(ui)) } else { ui.horizontal(|ui| add(ui)) };
    row(ui, &mut |ui: &mut Ui| {
        ui.label(RichText::new(if ed.is_new() { t!("Nuova tabella") } else { t!("Tabella") }).font(semibold(15.0)));
        // a narrow tab puts the name under the title, as wide as there is room for
        let name_w = if narrow { (full_w - 12.0).clamp(60.0, 240.0) } else { 240.0 };
        ui.add_enabled(editable, egui::TextEdit::singleline(&mut ed.cur.name).desired_width(name_w).hint_text(t!("nome della tabella")));
        if narrow {
            return;
        }
        if let Some(why) = off {
            ui.label(RichText::new(format!("🔒 {why}")).small().color(p.weak));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| buttons(ui, ed, save, reload));
    });
    if narrow {
        if let Some(why) = off {
            ui.add(egui::Label::new(RichText::new(format!("🔒 {why}")).small().color(p.weak)).wrap());
        }
        ui.horizontal_wrapped(|ui| buttons(ui, ed, save, reload));
    }
    ui.add_space(6.0);
    // sections
    ui.horizontal_wrapped(|ui| {
        let counts = [ed.cur.columns.len(), ed.cur.indexes.len(), ed.cur.fks.len()];
        let labels = [tf!("Colonne ({n})", n = counts[0]), tf!("Indici ({n})", n = counts[1]), tf!("Chiavi esterne ({n})", n = counts[2]), t!("Opzioni").to_string(), "SQL".to_string()];
        for (i, l) in labels.iter().enumerate() {
            if ui.selectable_label(ed.section == i as u8, RichText::new(l).font(if ed.section == i as u8 { semibold(13.0) } else { FontId::proportional(13.0) })).clicked() {
                ed.section = i as u8;
            }
        }
    });
    ui.separator();
    let col_names: Vec<String> = ed.cur.columns.iter().map(|c| c.name.clone()).filter(|n| !n.is_empty()).collect();
    egui::ScrollArea::both().id_salt("struct-body").auto_shrink([false, false]).show(ui, |ui| match ed.section {
        0 => columns_ui(ui, p, ed, &d, editable),
        1 => {
            let mut remove = None;
            if ed.cur.indexes.is_empty() {
                ui.label(RichText::new(t!("Nessun indice (oltre alla chiave primaria).")).color(p.weak));
            }
            egui::Grid::new("ix-grid").num_columns(5).spacing(vec2(12.0, 6.0)).striped(true).show(ui, |ui| {
                if !ed.cur.indexes.is_empty() {
                    for h in ["", t!("Nome"), t!("Colonne (in ordine)"), t!("Unico"), ""] {
                        ui.label(RichText::new(h).small().color(p.weak));
                    }
                    ui.end_row();
                }
                for (i, ix) in ed.cur.indexes.iter_mut().enumerate() {
                    let state = match &orig {
                        Some(o) if o.indexes.contains(ix) => None,
                        Some(o) if o.indexes.iter().any(|x| x.name == ix.name) => Some((t!("modificato"), p.folder)),
                        _ => Some((t!("nuovo"), p.ok)),
                    };
                    match state {
                        Some((t, c)) => ui.label(RichText::new("●").color(c)).on_hover_text(t),
                        None => ui.label(""),
                    };
                    ui.add_enabled_ui(editable, |ui| ui.add_sized(vec2(190.0, 22.0), egui::TextEdit::singleline(&mut ix.name)));
                    name_list(ui, ("ixc", i), &mut ix.columns, &col_names, editable, p);
                    ui.add_enabled(editable && !ix.constraint, egui::Checkbox::without_text(&mut ix.unique)).on_disabled_hover_text(t!("Indice di un vincolo UNIQUE"));
                    if ui.add_enabled(editable, egui::Button::new(RichText::new(t!("Elimina")).color(p.err))).clicked() {
                        remove = Some(i);
                    }
                    ui.end_row();
                }
            });
            if let Some(i) = remove {
                ed.cur.indexes.remove(i);
            }
            if let Some(o) = &orig {
                let gone: Vec<&IndexDef> = o.indexes.iter().filter(|x| !ed.cur.indexes.iter().any(|y| y.name == x.name)).collect();
                for g in gone {
                    ui.label(RichText::new(tf!("{nome}  ({colonne}) — verrà eliminato", nome = g.name, colonne = g.columns.join(", "))).strikethrough().color(p.err));
                }
            }
            ui.add_space(6.0);
            if ui.add_enabled(editable, egui::Button::new(t!("+ Aggiungi indice"))).clicked() {
                let n = ed.cur.indexes.len() + 1;
                ed.cur.indexes.push(IndexDef { name: format!("{}_idx{n}", ed.cur.name), ..Default::default() });
            }
        }
        2 => {
            let mut remove = None;
            if ed.cur.fks.is_empty() {
                ui.label(RichText::new(t!("Nessuna chiave esterna.")).color(p.weak));
            }
            for (i, f) in ed.cur.fks.iter_mut().enumerate() {
                let state = match &orig {
                    Some(o) if o.fks.contains(f) => None,
                    Some(o) if o.fks.iter().any(|x| x.name == f.name) => Some((t!("modificata"), p.folder)),
                    _ => Some((t!("nuova"), p.ok)),
                };
                egui::Frame::new().stroke(Stroke::new(1.0, state.map_or(p.border, |s| s.1))).corner_radius(CornerRadius::same(6)).inner_margin(Margin::same(8)).show(ui, |ui| {
                    ui.set_width(ui.available_width().min(820.0));
                    egui::Grid::new(("fk", i)).num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
                        ui.label(t!("Nome"));
                        ui.horizontal(|ui| {
                            ui.add_enabled(editable, egui::TextEdit::singleline(&mut f.name).desired_width(220.0));
                            if let Some((t, col)) = state {
                                ui.label(RichText::new(t).small().color(col));
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.add_enabled(editable, egui::Button::new(RichText::new(t!("Elimina")).color(p.err))).clicked() {
                                    remove = Some(i);
                                }
                            });
                        });
                        ui.end_row();
                        ui.label(t!("Colonne"));
                        name_list(ui, ("fkc", i), &mut f.columns, &col_names, editable, p);
                        ui.end_row();
                        ui.label(t!("Tabella di riferimento"));
                        ui.horizontal(|ui| {
                            ui.add_enabled(editable, egui::TextEdit::singleline(&mut f.ref_table).desired_width(220.0));
                            if editable && !names.tables.is_empty() {
                                ui.push_id(("fkt", i), |ui| {
                                    ui.menu_button("▾", |ui| {
                                        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                                            for t in &names.tables {
                                                if ui.button(t).clicked() {
                                                    f.ref_table = t.clone();
                                                    f.ref_columns.clear();
                                                    ui.close();
                                                }
                                            }
                                        });
                                    });
                                });
                            }
                        });
                        ui.end_row();
                        ui.label(t!("Colonne di riferimento"));
                        let short = f.ref_table.rsplit('.').next().unwrap_or("").to_lowercase();
                        let mut refs: Vec<String> = names.columns.get(&short).cloned().unwrap_or_default();
                        if short == ed.cur.name.to_lowercase() {
                            refs = col_names.clone();
                        }
                        name_list(ui, ("fkr", i), &mut f.ref_columns, &refs, editable, p);
                        ui.end_row();
                        for (label, rule, salt) in [("ON DELETE", &mut f.on_delete, "del"), ("ON UPDATE", &mut f.on_update, "upd")] { // i18n:ok, an id
                            ui.label(label);
                            ui.add_enabled_ui(editable, |ui| {
                                let shown = FK_RULES.iter().find(|r| r.0 == rule.as_str()).map(|r| tr(r.1)).unwrap_or(rule.as_str()).to_string();
                                egui::ComboBox::from_id_salt(("fkrule", i, salt)).selected_text(shown).width(160.0).show_ui(ui, |ui| {
                                    for (v, l) in FK_RULES {
                                        ui.selectable_value(rule, v.to_string(), tr(l));
                                    }
                                });
                            });
                            ui.end_row();
                        }
                    });
                });
                ui.add_space(6.0);
            }
            if let Some(i) = remove {
                ed.cur.fks.remove(i);
            }
            if let Some(o) = &orig {
                for g in o.fks.iter().filter(|x| !ed.cur.fks.iter().any(|y| y.name == x.name)) {
                    ui.label(RichText::new(tf!("{nome} → {tabella} — verrà eliminata", nome = g.name, tabella = g.ref_table)).strikethrough().color(p.err));
                }
            }
            if ui.add_enabled(editable, egui::Button::new(t!("+ Aggiungi chiave esterna"))).clicked() {
                let n = ed.cur.fks.len() + 1;
                ed.cur.fks.push(FkDef { name: format!("fk_{}_{n}", ed.cur.name), ..Default::default() });
            }
            if kind == DriverKind::Sqlite && !ed.is_new() {
                ui.label(RichText::new(t!("In SQLite cambiare le chiavi esterne richiede di ricostruire la tabella (fatto in automatico).")).small().color(p.weak));
            }
        }
        3 => {
            egui::Grid::new("opt-grid").num_columns(2).spacing(vec2(12.0, 8.0)).show(ui, |ui| {
                if d.supports_schemas() {
                    ui.label(t!("Schema"));
                    let r = ui.add_enabled(editable && ed.is_new(), egui::TextEdit::singleline(&mut ed.cur.schema).desired_width(220.0));
                    if !ed.is_new() {
                        r.on_disabled_hover_text(t!("Lo schema di una tabella esistente non si cambia da qui"));
                    }
                    ui.end_row();
                }
                if kind == DriverKind::MySql {
                    ui.label(t!("Motore"));
                    ui.horizontal(|ui| {
                        ui.add_enabled(editable, egui::TextEdit::singleline(&mut ed.cur.engine).desired_width(160.0));
                        if editable {
                            ui.menu_button("▾", |ui| {
                                for e in ["InnoDB", "MyISAM", "Aria", "MEMORY", "ARCHIVE"] {
                                    if ui.button(e).clicked() {
                                        ed.cur.engine = e.into();
                                        ui.close();
                                    }
                                }
                            });
                        }
                    });
                    ui.end_row();
                    ui.label(t!("Set di caratteri"));
                    ui.add_enabled(editable, egui::TextEdit::singleline(&mut ed.cur.charset).desired_width(160.0).hint_text("utf8mb4"));
                    ui.end_row();
                    ui.label(t!("Collation"));
                    ui.add_enabled(editable, egui::TextEdit::singleline(&mut ed.cur.collation).desired_width(220.0).hint_text("utf8mb4_unicode_ci"));
                    ui.end_row();
                }
                ui.label(t!("Commento"));
                let r = ui.add_enabled(editable && d.supports_comments(), egui::TextEdit::multiline(&mut ed.cur.comment).desired_width(420.0).desired_rows(2));
                if !d.supports_comments() {
                    r.on_disabled_hover_text(t!("SQLite non salva commenti su tabelle e colonne"));
                }
                ui.end_row();
            });
            if kind == DriverKind::Sqlite {
                ui.label(RichText::new(t!("SQLite non ha schemi, motori né set di caratteri.")).small().color(p.weak));
            }
        }
        _ => {
            let mut text = ddl::create_table(&d, &ed.cur).iter().map(|s| format!("{s};")).collect::<Vec<_>>().join("\n\n");
            if ed.dirty() && !ed.is_new() {
                let plan = ed.plan();
                text.push_str(&format!("\n\n{}\n", t!("-- Modifiche in attesa (verranno eseguite così):")));
                text.push_str(&plan.script_for(kind));
                for e in &plan.errors {
                    text.push_str(&format!("\n{}", tf!("-- Non si può fare: {errore}", errore = e)));
                }
            }
            ui.horizontal(|ui| {
                ui.label(RichText::new(t!("Codice completo di creazione, sempre aggiornato con le modifiche.")).color(p.weak));
                if ui.button(t!("Copia")).clicked() {
                    ui.ctx().copy_text(text.clone());
                }
            });
            let mut s = text.as_str();
            ui.add(egui::TextEdit::multiline(&mut s).code_editor().desired_width(f32::INFINITY).desired_rows(16));
        }
    });
}

fn columns_ui(ui: &mut Ui, p: &Palette, ed: &mut Editor, d: &Dialect, editable: bool) {
    let kind = ed.kind;
    let orig = ed.orig.clone();
    let can_move = ed.is_new() || d.supports_reorder();
    let move_why = if can_move { "" } else { d.reorder_note() };
    let mut action: Option<(usize, i32)> = None; // (row, -1 up / +1 down / 0 delete)
    let n = ed.cur.columns.len();
    let types = d.types();
    egui::Grid::new("col-grid").num_columns(11).spacing(vec2(8.0, 5.0)).striped(true).show(ui, |ui| {
        for h in ["", "", t!("Nome"), t!("Tipo"), t!("Lungh."), t!("Non nullo"), t!("Predefinito"), t!("Chiave"), t!("Autoincr."), t!("Commento"), ""] {
            ui.label(RichText::new(h).small().color(p.weak));
        }
        ui.end_row();
        for (i, c) in ed.cur.columns.iter_mut().enumerate() {
            let before = c.orig.as_ref().and_then(|o| orig.as_ref().and_then(|t| t.columns.iter().find(|x| &x.name == o)));
            let (mark, tip) = match (&orig, before) {
                (None, _) => (None, ""),
                (Some(_), None) => (Some(p.ok), t!("nuova colonna")),
                (Some(_), Some(b)) if !same_col(b, c) => (Some(p.folder), t!("modificata")),
                _ => (None, ""),
            };
            match mark {
                Some(col) => ui.label(RichText::new("●").color(col)).on_hover_text(tip),
                None => ui.label(""),
            };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let up = ui.add_enabled(editable && can_move && i > 0, egui::Button::new("▲").small().frame(false));
                let up = if !can_move { up.on_disabled_hover_text(move_why) } else { up };
                if up.clicked() {
                    action = Some((i, -1));
                }
                let dn = ui.add_enabled(editable && can_move && i + 1 < n, egui::Button::new("▼").small().frame(false));
                let dn = if !can_move { dn.on_disabled_hover_text(move_why) } else { dn };
                if dn.clicked() {
                    action = Some((i, 1));
                }
            });
            ui.add_enabled_ui(editable, |ui| ui.add_sized(vec2(125.0, 22.0), egui::TextEdit::singleline(&mut c.name)));
            let (mut base, mut args) = split_type(&c.data_type);
            let mut changed = false;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                changed |= ui.add_enabled(editable, egui::TextEdit::singleline(&mut base).desired_width(92.0)).changed();
                if editable {
                    ui.push_id(("ty", i), |ui| {
                        ui.menu_button("▾", |ui| {
                            egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                                for t in types {
                                    if ui.button(*t).clicked() {
                                        let (b, a) = split_type(t);
                                        base = b;
                                        args = a;
                                        changed = true;
                                        ui.close();
                                    }
                                }
                            });
                        });
                    });
                }
            });
            changed |= ui
                .add_enabled_ui(editable, |ui| ui.add_sized(vec2(50.0, 22.0), egui::TextEdit::singleline(&mut args).hint_text("—")))
                .inner
                .on_hover_text(t!("Lunghezza, oppure precisione,scala (es. 10,2)"))
                .changed();
            if changed {
                c.data_type = join_type(&base, &args);
            }
            ui.add_enabled(editable && !c.pk, egui::Checkbox::without_text(&mut c.not_null)).on_disabled_hover_text(t!("La chiave primaria non può essere nulla"));
            ui.add_enabled_ui(editable && !c.auto_inc, |ui| ui.add_sized(vec2(110.0, 22.0), egui::TextEdit::singleline(&mut c.default).hint_text(t!("espressione SQL"))))
                .inner
                .on_hover_text(t!("Un'espressione SQL scritta così com'è: 0, 'testo', CURRENT_TIMESTAMP… Si vede nell'anteprima prima di eseguire."));
            if ui.add_enabled(editable, egui::Checkbox::without_text(&mut c.pk)).changed() && c.pk {
                c.not_null = true;
            }
            let auto_why = match kind {
                DriverKind::SqlServer if before.is_some() && before.map(|b| b.auto_inc) == Some(c.auto_inc) => Some(t!("SQL Server non permette di aggiungere o togliere IDENTITY a una colonna esistente")),
                DriverKind::Sqlite if !c.pk => Some(t!("In SQLite l'autoincremento è possibile solo sulla chiave primaria INTEGER")),
                _ => None,
            };
            ui.add_enabled(editable && auto_why.is_none(), egui::Checkbox::without_text(&mut c.auto_inc)).on_disabled_hover_text(auto_why.unwrap_or(""));
            ui.add_enabled_ui(editable && d.supports_comments(), |ui| ui.add_sized(vec2(120.0, 22.0), egui::TextEdit::singleline(&mut c.comment)))
                .inner
                .on_disabled_hover_text(if d.supports_comments() { "" } else { t!("SQLite non salva commenti sulle colonne") });
            if ui.add_enabled(editable, egui::Button::new(RichText::new("✕").color(p.err))).on_hover_text(t!("Elimina la colonna")).clicked() {
                action = Some((i, 0));
            }
            ui.end_row();
        }
    });
    match action {
        Some((i, 0)) => {
            ed.cur.columns.remove(i);
        }
        Some((i, dir)) => {
            let j = (i as i32 + dir) as usize;
            ed.cur.columns.swap(i, j);
        }
        None => {}
    }
    // columns that will be dropped, with a way back
    if let Some(o) = &orig {
        let gone: Vec<ColumnDef> = o.columns.iter().filter(|x| !ed.cur.columns.iter().any(|c| c.orig.as_deref() == Some(x.name.as_str()))).cloned().collect();
        for g in gone {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{}  {}", g.name, g.data_type)).strikethrough().color(p.err));
                ui.label(RichText::new(t!("verrà eliminata con i suoi dati")).small().color(p.err));
                if ui.small_button(t!("Ripristina")).clicked() {
                    let pos = o.columns.iter().position(|x| x.name == g.name).unwrap_or(ed.cur.columns.len()).min(ed.cur.columns.len());
                    ed.cur.columns.insert(pos, g.clone());
                }
            });
        }
    }
    ui.add_space(6.0);
    if ui.add_enabled(editable, egui::Button::new(t!("+ Aggiungi colonna"))).clicked() {
        let ty = if kind == DriverKind::Sqlite { "TEXT" } else if kind == DriverKind::SqlServer { "nvarchar(255)" } else { "varchar(255)" };
        ed.cur.columns.push(ColumnDef { name: tf!("colonna{n}", n = ed.cur.columns.len() + 1), data_type: ty.into(), ..Default::default() });
    }
    if !can_move {
        ui.label(RichText::new(format!("{}.", d.reorder_note())).small().color(p.weak));
    }
    if ed.orig.is_some() && ed.dirty() {
        let plan = ed.plan();
        for e in &plan.errors {
            ui.label(RichText::new(format!("⛔ {e}")).color(p.err));
        }
        if !plan.warnings.is_empty() {
            let n = plan.warnings.len();
            let what = match n {
                1 => t!("⚠ 1 avviso: lo vedrai nell'anteprima prima di salvare").to_string(),
                n => tf!("⚠ {n} avvisi: li vedrai nell'anteprima prima di salvare", n = n),
            };
            ui.label(RichText::new(what).color(p.folder));
        }
    }
}

/// What Canc on the navigator asks to delete.
#[derive(Debug, PartialEq)]
enum CancOn {
    /// the row of a connection: "Eliminare la connessione?", as in its menu
    Connection,
    /// a table, a database… (`App::ask_delete`)
    Object,
    /// folders, columns and the rest can't be deleted from here
    Nothing,
}

fn canc_on(path: &[Seg]) -> CancOn {
    match path.last().map(|s| s.kind) {
        None => CancOn::Connection,
        Some(NodeKind::Table | NodeKind::View | NodeKind::Schema | NodeKind::Database | NodeKind::Collection | NodeKind::Index) => CancOn::Object,
        Some(_) => CancOn::Nothing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The statements written here (INSERT, UPDATE, a view to change) are the same in every
    /// language; the ones of `ddl.rs` have their own test there.
    #[test]
    fn templates_are_the_same_in_every_language() {
        let t = TableDef {
            name: "ordini".into(),
            columns: vec![
                ColumnDef { name: "id".into(), data_type: "integer".into(), pk: true, ..Default::default() },
                ColumnDef { name: "nota".into(), data_type: "varchar(20)".into(), ..Default::default() },
            ],
            ..Default::default()
        };
        let all = || {
            [DriverKind::Sqlite, DriverKind::Postgres, DriverKind::MySql, DriverKind::SqlServer].map(|k| {
                let path = [Seg::new(NodeKind::Database, "vendite"), Seg::new(NodeKind::Schema, "vendite")];
                [insert_template(k, &t), update_template(k, &t), view_edit_sql(&Dialect::new(k), &path, "aperti", "SELECT 1"), view_edit_sql(&Dialect::new(k), &path, "aperti", "CREATE VIEW aperti AS SELECT 1")]
            })
        };
        let italian = all();
        for l in [Lang::En, Lang::Pseudo] {
            assert_eq!(crate::i18n::with_lang(l, all), italian, "{l:?}");
        }
    }

    fn preview(environment: &str, change: Change) -> Preview {
        let cfg = ConnectionConfig { name: "Vendite Europa".into(), environment: environment.into(), ..Default::default() };
        let plan = DdlPlan { stmts: vec!["X".into()], ..Default::default() };
        Preview::new(Some(&cfg), 1, DriverKind::Postgres, change, plan, vec![], vec![], None)
    }

    /// The name asked before deleting on production, the warning about the lock and the button
    /// depend on the connection and on the change, not on the words shown.
    #[test]
    fn the_preview_decides_without_reading_its_own_words() {
        let mut drop = preview("prod", Change::Drop(Obj::Table, "clienti".into()));
        // the same window in English
        drop.env = Some("Production");
        drop.title = drop.change.title_in(Lang::En);
        assert_eq!((drop.name_to_type(), drop.warns_lock(), drop.button()), (Some("clienti"), false, "Elimina"));

        let mut empty = preview("prod", Change::Empty(Obj::Table, "clienti".into()));
        empty.env = Some("Production");
        empty.title = empty.change.title_in(Lang::En);
        assert_eq!((empty.name_to_type(), empty.warns_lock(), empty.button()), (Some("clienti"), true, "Svuota"));

        let mut alter = preview("prod", Change::Alter("clienti".into()));
        alter.env = Some("Production");
        assert_eq!((alter.name_to_type(), alter.warns_lock(), alter.button()), (None, true, "Esegui"));

        // the words of production on a connection that isn't
        let mut test = preview("dev", Change::Drop(Obj::Table, "clienti".into()));
        test.env = Some("Produzione");
        assert_eq!((test.name_to_type(), test.warns_lock()), (None, false));
    }

    /// Every change, as it's written in the log: "Copia diagnostica" hides all the names.
    #[test]
    fn log_lines_hide_every_name_in_the_diagnostics() {
        let n = || "buste_paga".to_string();
        let mut all: Vec<Change> = [Obj::Table, Obj::View, Obj::Schema, Obj::Database, Obj::Collection, Obj::Index]
            .into_iter()
            .flat_map(|o| [Change::Drop(o, n()), Change::Empty(o, n()), Change::Create(o, n())])
            .collect();
        all.extend([Change::CreateIndex(n()), Change::Rename(n(), n() + "_old"), Change::Duplicate(n(), n() + "_copia"), Change::Alter(n())]);
        let mut anon = crate::diagnostics::Anon::new(&Store::default());
        for c in &all {
            // as it's written; then the title in English, there or in an error quoted elsewhere
            for text in [format!("Struttura: {}", c.log()), format!("Struttura: {}", c.title_in(Lang::En)), format!("Errore «Vendite»: {}", c.title_in(Lang::En))] {
                let line = anon.apply(&format!("2026-11-20 10:00:00 {text} (1 istruzioni)"));
                assert!(!line.contains("buste_paga"), "{c:?}: {line}");
            }
            assert_ne!(c.title_in(Lang::En), c.log(), "not translated");
        }
        assert_eq!(Change::Drop(Obj::Index, "ix".into()).log(), "Eliminare l'indice «ix»?");
    }

    #[test]
    fn templates_quote_every_name() {
        let t = TableDef {
            schema: "vendite".into(),
            name: "ordini \"x\"".into(),
            columns: vec![
                ColumnDef { name: "id".into(), data_type: "integer".into(), pk: true, auto_inc: true, ..Default::default() },
                ColumnDef { name: "cliente ]".into(), data_type: "varchar(50)".into(), ..Default::default() },
                ColumnDef { name: "totale".into(), data_type: "numeric(10,2)".into(), ..Default::default() },
            ],
            ..Default::default()
        };
        assert_eq!(insert_template(DriverKind::Postgres, &t), "INSERT INTO \"vendite\".\"ordini \"\"x\"\"\" (\"cliente ]\", \"totale\")\nVALUES ('', 0);\n");
        assert_eq!(update_template(DriverKind::SqlServer, &t), "UPDATE [vendite].[ordini \"x\"]\nSET [cliente ]]] = '',\n    [totale] = 0\nWHERE [id] = 0;\n");
    }

    #[test]
    fn paths_of_folders_and_containers() {
        let pg = vec![Seg::new(NodeKind::Folder, "databases"), Seg::new(NodeKind::Database, "shop"), Seg::new(NodeKind::Schema, "s 1"), Seg::new(NodeKind::Folder, "tables"), Seg::new(NodeKind::Table, "t")];
        assert_eq!(container(DriverKind::Postgres, &pg), "s 1");
        assert_eq!(folder_path(DriverKind::Postgres, &pg, "views", None), vec![pg[0].clone(), pg[1].clone(), pg[2].clone(), Seg::new(NodeKind::Folder, "views")]);
        let db_only = &pg[..2];
        assert_eq!(folder_path(DriverKind::Postgres, db_only, "tables", None)[2], Seg::new(NodeKind::Schema, "public"));
        let my = vec![Seg::new(NodeKind::Folder, "databases"), Seg::new(NodeKind::Database, "app"), Seg::new(NodeKind::Folder, "tables"), Seg::new(NodeKind::Table, "t")];
        assert_eq!(holder(DriverKind::MySql, &my, "t").db, "app");
        let lite = vec![Seg::new(NodeKind::Folder, "tables"), Seg::new(NodeKind::Table, "t")];
        assert_eq!(folder_path(DriverKind::Sqlite, &lite, "tables", None), vec![Seg::new(NodeKind::Folder, "tables")]);
    }

    #[test]
    fn views_become_editable_statements() {
        let d = Dialect::new(DriverKind::SqlServer);
        assert_eq!(view_edit_sql(&d, &[], "v", "CREATE VIEW dbo.v AS SELECT 1 AS a"), "ALTER VIEW dbo.v AS SELECT 1 AS a;\n");
        let d = Dialect::new(DriverKind::Sqlite);
        assert_eq!(view_edit_sql(&d, &[], "v x", "CREATE VIEW \"v x\" AS SELECT 1"), "DROP VIEW \"v x\";\nCREATE VIEW \"v x\" AS SELECT 1;\n");
        let d = Dialect::new(DriverKind::Postgres);
        assert_eq!(view_edit_sql(&d, &[Seg::new(NodeKind::Schema, "s")], "v", " SELECT 1;"), "CREATE OR REPLACE VIEW \"s\".\"v\" AS\nSELECT 1;\n");
    }

    #[test]
    fn canc_on_a_connection_asks_to_delete_it() {
        let on = |k: NodeKind| canc_on(&[Seg::new(NodeKind::Folder, "tables"), Seg::new(k, "x")]);
        assert_eq!(canc_on(&[]), CancOn::Connection);
        assert_eq!([on(NodeKind::Table), on(NodeKind::Collection), on(NodeKind::Index)], [CancOn::Object, CancOn::Object, CancOn::Object]);
        assert_eq!([on(NodeKind::Column), on(NodeKind::Folder), on(NodeKind::Info)], [CancOn::Nothing, CancOn::Nothing, CancOn::Nothing]);
    }

    #[test]
    fn types_split_into_base_and_length() {
        assert_eq!(split_type("numeric(10,2)"), ("numeric".to_string(), "10,2".to_string()));
        assert_eq!(join_type("varchar", "80"), "varchar(80)");
        assert_eq!(join_type("text", ""), "text");
    }

    /// The definition comes from the server: multi-byte characters near the start and comments
    /// before CREATE never crash the app.
    #[test]
    fn view_definitions_with_comments_and_accents() {
        let ms = Dialect::new(DriverKind::SqlServer);
        assert_eq!(view_edit_sql(&ms, &[], "v", "-- àà\nCREATE VIEW dbo.v AS SELECT 1"), "-- àà\nALTER VIEW dbo.v AS SELECT 1;\n");
        assert_eq!(view_edit_sql(&ms, &[], "v", "/* è /* annidato */ ancora */\r\ncreate view dbo.v as select 1"), "/* è /* annidato */ ancora */\r\nALTER view dbo.v as select 1;\n");
        let lite = Dialect::new(DriverKind::Sqlite);
        assert_eq!(view_edit_sql(&lite, &[], "v", "/* è */ CREATE VIEW v AS SELECT 1"), "DROP VIEW \"v\";\n/* è */ CREATE VIEW v AS SELECT 1;\n");
        for kind in [DriverKind::SqlServer, DriverKind::Sqlite, DriverKind::Postgres, DriverKind::MySql] {
            let d = Dialect::new(kind);
            // byte 6 inside "à", an unfinished comment, only a comment: no panic, and not taken
            // for CREATE (the whole text becomes the body of the view)
            for def in ["CREATà VIEW v AS SELECT 1", "ààà", "/* è", "-- è", "CREATEVIEW", "-- x\nCREAT"] {
                let sql = view_edit_sql(&d, &[], "v", def);
                assert!(sql.contains(&format!(" AS\n{def};")), "{kind:?} {def}: {sql}");
            }
        }
    }
}
