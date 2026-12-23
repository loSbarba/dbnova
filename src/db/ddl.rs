//! The structure of tables (columns, indexes, foreign keys, options) and the SQL that creates or
//! changes it, for every SQL database (SQLite, PostgreSQL, MySQL/MariaDB, SQL Server), plus the
//! MongoDB commands for collections and indexes.
//!
//! Names always go through `quote_ident`; comments and other text through `text_lit` (an escape
//! that is safe for that database). Default values are SQL expressions written by the person:
//! they go in as written, and the preview shows them before anything runs.

use super::quote_ident;
use crate::model::DriverKind;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColumnDef {
    pub name: String,
    /// the name it has in the database (None: a new column)
    pub orig: Option<String>,
    /// the whole type as written: "varchar(50)", "numeric(10,2)", "INTEGER"
    pub data_type: String,
    pub not_null: bool,
    /// an SQL expression ("0", "'n/d'", "CURRENT_TIMESTAMP"); empty = none
    pub default: String,
    pub pk: bool,
    pub auto_inc: bool,
    pub comment: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct IndexDef {
    pub name: String,
    pub columns: Vec<String>,
    pub unique: bool,
    /// made by a UNIQUE constraint: dropped with DROP CONSTRAINT (PostgreSQL, SQL Server) or by
    /// rebuilding the table (SQLite)
    pub constraint: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FkDef {
    pub name: String,
    pub columns: Vec<String>,
    /// the referenced table's schema (PostgreSQL, SQL Server) or database (MySQL); empty = same
    pub ref_schema: String,
    pub ref_table: String,
    pub ref_columns: Vec<String>,
    /// "" (database default), "CASCADE", "SET NULL", "SET DEFAULT", "RESTRICT", "NO ACTION"
    pub on_delete: String,
    pub on_update: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableDef {
    /// MySQL: the database the table is in
    pub db: String,
    /// PostgreSQL / SQL Server: the schema
    pub schema: String,
    pub name: String,
    pub columns: Vec<ColumnDef>,
    pub indexes: Vec<IndexDef>,
    pub fks: Vec<FkDef>,
    /// MySQL / MariaDB
    pub engine: String,
    pub charset: String,
    pub collation: String,
    pub comment: String,
    /// the primary key constraint's name (PostgreSQL, SQL Server), to drop it
    pub pk_name: String,
    /// SQLite: the table's triggers (CREATE TRIGGER …), made again after a rebuild
    pub triggers: Vec<String>,
}

impl TableDef {
    pub fn pk_columns(&self) -> Vec<String> {
        self.columns.iter().filter(|c| c.pk).map(|c| c.name.clone()).collect()
    }
}

/// The database and what it can do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dialect {
    pub kind: DriverKind,
    /// server (or SQLite library) version
    pub version: (u32, u32, u32),
    pub mariadb: bool,
}

impl Dialect {
    pub fn new(kind: DriverKind) -> Self {
        Dialect { kind, version: (99, 0, 0), mariadb: false }
    }
    fn at_least(&self, v: (u32, u32, u32)) -> bool {
        self.version >= v
    }
    pub fn supports_comments(&self) -> bool {
        !matches!(self.kind, DriverKind::Sqlite | DriverKind::Csv)
    }
    pub fn supports_schemas(&self) -> bool {
        matches!(self.kind, DriverKind::Postgres | DriverKind::SqlServer)
    }
    /// The order of columns can be changed (MySQL/MariaDB with AFTER; SQLite by rebuilding).
    pub fn supports_reorder(&self) -> bool {
        matches!(self.kind, DriverKind::MySql | DriverKind::Sqlite)
    }
    /// Structure changes run inside a transaction (all or nothing).
    pub fn transactional_ddl(&self) -> bool {
        matches!(self.kind, DriverKind::Postgres | DriverKind::SqlServer | DriverKind::Sqlite)
    }
    /// Why the order of columns can't be changed here.
    pub fn reorder_note(&self) -> &'static str {
        match self.kind {
            DriverKind::Postgres => t!("PostgreSQL non permette di spostare le colonne: l'ordine resta quello di creazione"),
            DriverKind::SqlServer => t!("SQL Server non permette di spostare le colonne con ALTER TABLE"),
            _ => "",
        }
    }
    /// The usual column types, for the menu (the person can also write any other).
    pub fn types(&self) -> &'static [&'static str] {
        match self.kind {
            DriverKind::Postgres => &[
                "integer", "bigint", "smallint", "numeric(10,2)", "real", "double precision", "boolean", "text", "varchar(255)", "char(10)", "date",
                "timestamp", "timestamptz", "time", "interval", "uuid", "json", "jsonb", "bytea",
            ],
            DriverKind::MySql => &[
                "int", "bigint", "smallint", "tinyint", "decimal(10,2)", "float", "double", "boolean", "varchar(255)", "char(10)", "text", "mediumtext",
                "longtext", "date", "datetime", "timestamp", "time", "year", "json", "blob", "enum('a','b')",
            ],
            DriverKind::SqlServer => &[
                "int", "bigint", "smallint", "tinyint", "decimal(10,2)", "float", "real", "bit", "nvarchar(255)", "nvarchar(max)", "varchar(255)", "nchar(10)",
                "date", "datetime2", "datetimeoffset", "time", "uniqueidentifier", "varbinary(max)",
            ],
            _ => &["INTEGER", "REAL", "TEXT", "BLOB", "NUMERIC", "BOOLEAN", "DATE", "DATETIME", "VARCHAR(255)"],
        }
    }
}

/// What a change of structure will do: statements, and what to tell the person first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DdlPlan {
    /// run before the transaction (SQLite: PRAGMA foreign_keys=OFF)
    pub pre: Vec<String>,
    pub stmts: Vec<String>,
    /// run after it (SQLite: PRAGMA foreign_keys=ON)
    pub post: Vec<String>,
    /// all statements in one transaction
    pub transactional: bool,
    /// may lose data: dropped columns, shorter types…
    pub warnings: Vec<String>,
    /// can't be done on this database: nothing runs
    pub errors: Vec<String>,
    /// facts worth knowing (SQLite rebuild, MySQL commits each statement)
    pub notes: Vec<String>,
    /// SQLite: the table is rebuilt (new table, copy, drop, rename)
    pub rebuild: bool,
    /// runs as an administration command (DROP DATABASE: outside any database it would drop)
    pub admin: bool,
    /// MongoDB: the database the commands run on, as the server named it. It is switched to
    /// directly, never by reading back the `use …` line shown in the preview.
    pub database: Option<String>,
}

impl DdlPlan {
    pub fn is_empty(&self) -> bool {
        self.stmts.is_empty() && self.pre.is_empty() && self.post.is_empty()
    }
    /// Everything that will run, in order, as one script (for the preview and "Copia nell'editor").
    #[cfg(test)]
    pub fn script(&self) -> String {
        self.script_for(DriverKind::Sqlite)
    }
    /// The script with this database's own transaction words (SQL Server: BEGIN TRANSACTION).
    pub fn script_for(&self, kind: DriverKind) -> String {
        if kind == DriverKind::MongoDb {
            return self.stmts.join("\n");
        }
        let (begin, commit) = if kind == DriverKind::SqlServer { ("BEGIN TRANSACTION", "COMMIT TRANSACTION") } else { ("BEGIN", "COMMIT") };
        let mut out = Vec::new();
        out.extend(self.pre.iter().cloned());
        if self.transactional && !self.stmts.is_empty() {
            out.push(begin.into());
        }
        out.extend(self.stmts.iter().cloned());
        if self.transactional && !self.stmts.is_empty() {
            out.push(commit.into());
        }
        out.extend(self.post.iter().cloned());
        out.iter().map(|s| format!("{};", s.trim_end_matches(';'))).collect::<Vec<_>>().join("\n")
    }
    fn simple(kind: DriverKind, stmts: Vec<String>) -> DdlPlan {
        DdlPlan { stmts, transactional: Dialect::new(kind).transactional_ddl(), ..Default::default() }
    }
}

// ------------------------------------------------------------------------------------- text

/// A text value (comments, names passed to procedures) safe for this database.
pub fn text_lit(kind: DriverKind, s: &str) -> String {
    match kind {
        // E'' reads backslashes the same whatever standard_conforming_strings says
        DriverKind::Postgres if s.contains('\\') => format!("E'{}'", s.replace('\\', "\\\\").replace('\'', "''")),
        DriverKind::MySql => format!("'{}'", s.replace('\\', "\\\\").replace('\'', "''")),
        DriverKind::SqlServer => format!("N'{}'", s.replace('\'', "''")),
        _ => format!("'{}'", s.replace('\'', "''")),
    }
}

fn q(kind: DriverKind, s: &str) -> String {
    quote_ident(kind, s)
}

fn qlist(kind: DriverKind, cols: &[String]) -> String {
    cols.iter().map(|c| q(kind, c)).collect::<Vec<_>>().join(", ")
}

/// The table's full name: "schema"."t", [schema].[t], `db`.`t` or "t".
pub fn qualified(d: &Dialect, t: &TableDef, name: &str) -> String {
    let k = d.kind;
    match k {
        DriverKind::Postgres | DriverKind::SqlServer if !t.schema.is_empty() => format!("{}.{}", q(k, &t.schema), q(k, name)),
        DriverKind::MySql if !t.db.is_empty() => format!("{}.{}", q(k, &t.db), q(k, name)),
        _ => q(k, name),
    }
}

/// "schema.t" for procedures that take a name as text (SQL Server's sp_rename).
fn dotted(t: &TableDef, name: &str) -> String {
    if t.schema.is_empty() { name.to_string() } else { format!("{}.{}", t.schema, name) }
}

fn is_integer_type(t: &str) -> bool {
    let l = t.trim().to_lowercase();
    ["int", "integer", "bigint", "smallint", "tinyint", "mediumint", "int4", "int8", "int2"].iter().any(|x| l == *x || l.starts_with(&format!("{x}(")) || l.starts_with(&format!("{x} ")))
}

// ------------------------------------------------------------------------------------- columns

/// SQLite: the single INTEGER PRIMARY KEY AUTOINCREMENT column, written inline.
fn sqlite_inline_pk(t: &TableDef) -> Option<&ColumnDef> {
    let pks: Vec<&ColumnDef> = t.columns.iter().filter(|c| c.pk).collect();
    match pks.as_slice() {
        [c] if c.auto_inc => Some(c),
        _ => None,
    }
}

/// One column as it goes in CREATE TABLE / ADD COLUMN.
pub fn column_sql(d: &Dialect, t: &TableDef, c: &ColumnDef) -> String {
    let k = d.kind;
    let mut s = q(k, &c.name);
    let ty = if c.data_type.trim().is_empty() { "text".to_string() } else { c.data_type.trim().to_string() };
    match k {
        DriverKind::Postgres => {
            if c.auto_inc && !d.at_least((10, 0, 0)) {
                // before PostgreSQL 10: serial types
                let serial = match ty.to_lowercase().as_str() {
                    "bigint" | "int8" => "bigserial",
                    "smallint" | "int2" => "smallserial",
                    _ => "serial",
                };
                s.push_str(&format!(" {serial}"));
            } else {
                s.push_str(&format!(" {ty}"));
                if c.auto_inc {
                    s.push_str(" GENERATED BY DEFAULT AS IDENTITY");
                }
            }
            if c.not_null {
                s.push_str(" NOT NULL");
            }
            if !c.default.trim().is_empty() && !c.auto_inc {
                s.push_str(&format!(" DEFAULT {}", c.default.trim()));
            }
        }
        DriverKind::MySql => {
            s.push_str(&format!(" {ty}"));
            s.push_str(if c.not_null || c.pk { " NOT NULL" } else { " NULL" });
            if !c.default.trim().is_empty() && !c.auto_inc {
                s.push_str(&format!(" DEFAULT {}", c.default.trim()));
            }
            if c.auto_inc {
                s.push_str(" AUTO_INCREMENT");
            }
            if !c.comment.is_empty() {
                s.push_str(&format!(" COMMENT {}", text_lit(k, &c.comment)));
            }
        }
        DriverKind::SqlServer => {
            s.push_str(&format!(" {ty}"));
            if c.auto_inc {
                s.push_str(" IDENTITY(1,1)");
            }
            s.push_str(if c.not_null || c.pk { " NOT NULL" } else { " NULL" });
            if !c.default.trim().is_empty() && !c.auto_inc {
                s.push_str(&format!(" DEFAULT ({})", c.default.trim()));
            }
        }
        _ => {
            if sqlite_inline_pk(t).is_some_and(|p| p.name == c.name) {
                // the rowid alias: only INTEGER PRIMARY KEY autoincrements
                s.push_str(" INTEGER PRIMARY KEY AUTOINCREMENT");
            } else {
                s.push_str(&format!(" {ty}"));
            }
            if c.not_null {
                s.push_str(" NOT NULL");
            }
            if !c.default.trim().is_empty() {
                s.push_str(&format!(" DEFAULT ({})", c.default.trim()));
            }
        }
    }
    s
}

fn fk_clause(d: &Dialect, t: &TableDef, f: &FkDef) -> String {
    let k = d.kind;
    let target = if f.ref_schema.is_empty() {
        match k {
            DriverKind::Postgres | DriverKind::SqlServer if !t.schema.is_empty() => format!("{}.{}", q(k, &t.schema), q(k, &f.ref_table)),
            _ => q(k, &f.ref_table),
        }
    } else {
        format!("{}.{}", q(k, &f.ref_schema), q(k, &f.ref_table))
    };
    let mut s = format!("FOREIGN KEY ({}) REFERENCES {target} ({})", qlist(k, &f.columns), qlist(k, &f.ref_columns));
    for (what, v) in [("ON DELETE", &f.on_delete), ("ON UPDATE", &f.on_update)] {
        let v = v.trim().to_uppercase();
        if ["CASCADE", "SET NULL", "SET DEFAULT", "RESTRICT", "NO ACTION"].contains(&v.as_str()) {
            // SQL Server has no RESTRICT
            let v = if k == DriverKind::SqlServer && v == "RESTRICT" { "NO ACTION".to_string() } else { v };
            s.push_str(&format!(" {what} {v}"));
        }
    }
    s
}

fn index_sql(d: &Dialect, t: &TableDef, i: &IndexDef) -> String {
    let k = d.kind;
    let unique = if i.unique { "UNIQUE " } else { "" };
    let on = qualified(d, t, &t.name);
    // PostgreSQL / SQLite: an index lives in the table's schema; its name is not qualified at creation
    format!("CREATE {unique}INDEX {} ON {on} ({})", q(k, &i.name), qlist(k, &i.columns))
}

fn drop_index_sql(d: &Dialect, t: &TableDef, name: &str) -> String {
    let k = d.kind;
    match k {
        DriverKind::Postgres if !t.schema.is_empty() => format!("DROP INDEX {}.{}", q(k, &t.schema), q(k, name)),
        DriverKind::MySql | DriverKind::SqlServer => format!("DROP INDEX {} ON {}", q(k, name), qualified(d, t, &t.name)),
        _ => format!("DROP INDEX {}", q(k, name)),
    }
}

/// SQL Server: the comment (MS_Description) of the table or of one of its columns.
fn mssql_comment(t: &TableDef, column: Option<&str>, comment: &str, existed: bool) -> Vec<String> {
    let k = DriverKind::SqlServer;
    let schema = if t.schema.is_empty() { "dbo" } else { t.schema.as_str() };
    let mut target = format!("@level0type = N'SCHEMA', @level0name = {}, @level1type = N'TABLE', @level1name = {}", text_lit(k, schema), text_lit(k, &t.name));
    if let Some(c) = column {
        target.push_str(&format!(", @level2type = N'COLUMN', @level2name = {}", text_lit(k, c)));
    }
    let mut out = Vec::new();
    if existed {
        out.push(format!("EXEC sp_dropextendedproperty @name = N'MS_Description', {target}"));
    }
    if !comment.is_empty() {
        out.push(format!("EXEC sp_addextendedproperty @name = N'MS_Description', @value = {}, {target}", text_lit(k, comment)));
    }
    out
}

/// SQL Server: drops the default constraint of a column, whatever its generated name.
fn mssql_drop_default(d: &Dialect, t: &TableDef, column: &str) -> String {
    let k = DriverKind::SqlServer;
    let table = qualified(d, t, &t.name);
    format!(
        "DECLARE @df sysname = (SELECT dc.name FROM sys.default_constraints dc JOIN sys.columns c ON c.object_id = dc.parent_object_id AND c.column_id = dc.parent_column_id WHERE dc.parent_object_id = OBJECT_ID({}) AND c.name = {}); IF @df IS NOT NULL EXEC(N'ALTER TABLE {} DROP CONSTRAINT ' + QUOTENAME(@df))",
        text_lit(k, &table),
        text_lit(k, column),
        table.replace('\'', "''")
    )
}

// ------------------------------------------------------------------------------------- create

/// CREATE TABLE with its primary key and foreign keys, then its indexes and comments.
pub fn create_table(d: &Dialect, t: &TableDef) -> Vec<String> {
    create_table_named(d, t, &t.name, true)
}

fn create_table_named(d: &Dialect, t: &TableDef, name: &str, with_indexes: bool) -> Vec<String> {
    let k = d.kind;
    let mut parts: Vec<String> = t.columns.iter().map(|c| format!("  {}", column_sql(d, t, c))).collect();
    let pks = t.pk_columns();
    let inline = k == DriverKind::Sqlite && sqlite_inline_pk(t).is_some();
    if !pks.is_empty() && !inline {
        let cname = if t.pk_name.is_empty() || k == DriverKind::Sqlite || k == DriverKind::MySql { String::new() } else { format!("CONSTRAINT {} ", q(k, &t.pk_name)) };
        parts.push(format!("  {cname}PRIMARY KEY ({})", qlist(k, &pks)));
    }
    for f in &t.fks {
        let cname = if f.name.is_empty() { String::new() } else { format!("CONSTRAINT {} ", q(k, &f.name)) };
        parts.push(format!("  {cname}{}", fk_clause(d, t, f)));
    }
    let mut s = format!("CREATE TABLE {} (\n{}\n)", qualified(d, t, name), parts.join(",\n"));
    if k == DriverKind::MySql {
        if !t.engine.trim().is_empty() {
            s.push_str(&format!(" ENGINE={}", ident_word(&t.engine)));
        }
        if !t.charset.trim().is_empty() {
            s.push_str(&format!(" DEFAULT CHARSET={}", ident_word(&t.charset)));
        }
        if !t.collation.trim().is_empty() {
            s.push_str(&format!(" COLLATE={}", ident_word(&t.collation)));
        }
        if !t.comment.is_empty() {
            s.push_str(&format!(" COMMENT={}", text_lit(k, &t.comment)));
        }
    }
    let mut out = vec![s];
    let mut named = t.clone();
    named.name = name.to_string();
    if with_indexes {
        for i in &t.indexes {
            out.push(index_sql(d, &named, i));
        }
    }
    match k {
        DriverKind::Postgres => {
            if !t.comment.is_empty() {
                out.push(format!("COMMENT ON TABLE {} IS {}", qualified(d, t, name), text_lit(k, &t.comment)));
            }
            for c in t.columns.iter().filter(|c| !c.comment.is_empty()) {
                out.push(format!("COMMENT ON COLUMN {}.{} IS {}", qualified(d, t, name), q(k, &c.name), text_lit(k, &c.comment)));
            }
        }
        DriverKind::SqlServer => {
            if !t.comment.is_empty() {
                out.extend(mssql_comment(&named, None, &t.comment, false));
            }
            for c in t.columns.iter().filter(|c| !c.comment.is_empty()) {
                out.extend(mssql_comment(&named, Some(&c.name), &c.comment, false));
            }
        }
        _ => {}
    }
    out
}

/// Engine, charset and collation names: letters, digits and _ only.
fn ident_word(s: &str) -> String {
    s.trim().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect()
}

pub fn create_table_plan(d: &Dialect, t: &TableDef) -> DdlPlan {
    let mut p = DdlPlan::simple(d.kind, create_table(d, t));
    validate(d, t, &mut p);
    mysql_note(d, &mut p);
    p
}

fn mysql_note(d: &Dialect, p: &mut DdlPlan) {
    if d.kind == DriverKind::MySql && p.stmts.len() > 1 {
        p.notes.push(t!("MySQL/MariaDB conferma ogni istruzione di struttura da sola: se una fallisce, quelle prima restano applicate.").into());
    }
}

/// Things that can't work, whatever the database says.
fn validate(d: &Dialect, t: &TableDef, p: &mut DdlPlan) {
    if t.name.trim().is_empty() {
        p.errors.push(t!("La tabella non ha un nome.").into());
    }
    if t.columns.is_empty() {
        p.errors.push(t!("La tabella non ha colonne.").into());
    }
    let mut seen = std::collections::HashSet::new();
    for c in &t.columns {
        if c.name.trim().is_empty() {
            p.errors.push(t!("C'è una colonna senza nome.").into());
        } else if !seen.insert(c.name.to_lowercase()) {
            p.errors.push(tf!("La colonna «{colonna}» compare due volte.", colonna = c.name));
        }
        if c.auto_inc && !is_integer_type(&c.data_type) {
            p.errors.push(tf!("L'autoincremento richiede un tipo intero (colonna «{colonna}»).", colonna = c.name));
        }
        if !type_is_safe(d.kind, &c.data_type) {
            p.errors.push(tf!("Il tipo della colonna «{colonna}» non è valido: non può contenere ; né commenti, e le parentesi devono essere bilanciate.", colonna = c.name));
        }
    }
    let autos: Vec<&ColumnDef> = t.columns.iter().filter(|c| c.auto_inc).collect();
    if autos.len() > 1 && matches!(d.kind, DriverKind::MySql | DriverKind::SqlServer | DriverKind::Sqlite) {
        p.errors.push(t!("Questo database ammette una sola colonna con autoincremento.").into());
    }
    if d.kind == DriverKind::Sqlite && autos.len() == 1 && (!autos[0].pk || t.columns.iter().filter(|c| c.pk).count() > 1) {
        p.errors.push(t!("In SQLite l'autoincremento è possibile solo sulla chiave primaria fatta da una sola colonna INTEGER.").into());
    }
    if d.kind == DriverKind::MySql && autos.len() == 1 && !autos[0].pk && !t.indexes.iter().any(|i| i.columns.first() == Some(&autos[0].name)) {
        p.errors.push(tf!("In MySQL la colonna con AUTO_INCREMENT («{colonna}») deve essere chiave primaria o avere un indice.", colonna = autos[0].name));
    }
    for i in &t.indexes {
        if i.name.trim().is_empty() || i.columns.is_empty() {
            p.errors.push(t!("Ogni indice ha bisogno di un nome e di almeno una colonna.").into());
        }
    }
    for f in &t.fks {
        if f.columns.is_empty() || f.ref_table.trim().is_empty() || f.columns.len() != f.ref_columns.len() {
            p.errors.push(tf!("La chiave esterna «{nome}» deve avere le colonne, la tabella di riferimento e lo stesso numero di colonne di riferimento.", nome = f.name));
        }
    }
}

/// A column type goes into the SQL as written (it can have lengths, enum values, quoted
/// names of user-defined types): nothing in it may end the statement or start a comment.
/// Outside quoted parts: no `;`, `--`, `/*`, `*/`, `#`, no backslash, and balanced parentheses;
/// every quoted part closed.
fn type_is_safe(kind: DriverKind, ty: &str) -> bool {
    if ty.contains('\\') {
        return false;
    }
    let chars: Vec<char> = ty.chars().collect();
    let closer = |c: char| match c {
        '\'' | '"' => Some(c),
        '`' if matches!(kind, DriverKind::MySql | DriverKind::Sqlite) => Some('`'),
        '[' if matches!(kind, DriverKind::SqlServer | DriverKind::Sqlite) => Some(']'),
        _ => None,
    };
    let (mut depth, mut i) = (0i32, 0);
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if let Some(end) = closer(c) {
            // to the closing character; doubled, it stands for itself
            i += 1;
            loop {
                match chars.get(i) {
                    None => return false,
                    Some(&x) if x == end && chars.get(i + 1) == Some(&end) => i += 2,
                    Some(&x) if x == end => break,
                    Some(_) => i += 1,
                }
            }
        } else {
            match (c, next) {
                (';', _) | ('#', _) | ('-', Some('-')) | ('/', Some('*')) | ('*', Some('/')) => return false,
                ('(', _) => depth += 1,
                (')', _) => {
                    depth -= 1;
                    if depth < 0 {
                        return false;
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    depth == 0
}

// ------------------------------------------------------------------------------------- changes

/// "varchar(50)" → ("varchar", Some(50)): to notice a shorter length.
fn type_len(t: &str) -> (String, Option<u64>) {
    let l = t.trim().to_lowercase();
    match l.split_once('(') {
        Some((base, rest)) => (base.trim().to_string(), rest.split([',', ')']).next().and_then(|n| n.trim().parse().ok())),
        None => (l, None),
    }
}

fn same_type(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// Warnings about data that a change of a column can lose.
fn column_warnings(old: &ColumnDef, new: &ColumnDef, out: &mut Vec<String>) {
    if !same_type(&old.data_type, &new.data_type) {
        let (ob, ol) = type_len(&old.data_type);
        let (nb, nl) = type_len(&new.data_type);
        if ob == nb && matches!((ol, nl), (Some(a), Some(b)) if b < a) {
            out.push(tf!("La colonna «{colonna}» passa da {vecchio} a {nuovo}: i valori più lunghi possono essere troncati o far fallire l'operazione.", colonna = new.name, vecchio = old.data_type, nuovo = new.data_type));
        } else {
            out.push(tf!("Cambio di tipo di «{colonna}» ({vecchio} → {nuovo}): i valori che non si possono convertire fanno fallire l'operazione o vengono persi.", colonna = new.name, vecchio = old.data_type, nuovo = new.data_type));
        }
    }
    if new.not_null && !old.not_null && !new.pk {
        if new.default.trim().is_empty() {
            out.push(tf!("«{colonna}» diventa obbligatoria (NOT NULL): se contiene valori nulli l'operazione fallisce. Indica un valore predefinito: le righe vuote lo riceveranno.", colonna = new.name));
        } else {
            out.push(tf!("«{colonna}» diventa obbligatoria (NOT NULL): le righe con valore nullo ricevono il valore predefinito {valore}.", colonna = new.name, valore = new.default.trim()));
        }
    }
}

/// The column becomes NOT NULL and has a default: its empty values are filled with it first.
fn fills_nulls(old: &ColumnDef, new: &ColumnDef) -> bool {
    new.not_null && !old.not_null && !new.pk && !new.default.trim().is_empty()
}

/// UPDATE … SET col = default WHERE col IS NULL, before a column becomes NOT NULL.
fn fill_nulls_sql(d: &Dialect, t: &TableDef, col: &str, default: &str) -> String {
    let c = q(d.kind, col);
    format!("UPDATE {} SET {c} = {} WHERE {c} IS NULL", qualified(d, t, &t.name), default.trim())
}

/// The statements that turn `old` into `new` (matched by `orig` names), with warnings.
pub fn alter_table(d: &Dialect, old: &TableDef, new: &TableDef) -> DdlPlan {
    let mut p = DdlPlan { transactional: d.transactional_ddl(), ..Default::default() };
    validate(d, new, &mut p);
    if !p.errors.is_empty() {
        return p;
    }
    if d.kind == DriverKind::Sqlite {
        sqlite_alter(d, old, new, &mut p);
    } else {
        server_alter(d, old, new, &mut p);
    }
    if !new.name.is_empty() && new.name != old.name && !p.rebuild {
        p.stmts.extend(rename_table_stmts(d, old, &new.name));
    }
    mysql_note(d, &mut p);
    p
}

fn kept<'a>(old: &'a TableDef, c: &ColumnDef) -> Option<&'a ColumnDef> {
    c.orig.as_ref().and_then(|o| old.columns.iter().find(|x| &x.name == o))
}

fn dropped<'a>(old: &'a TableDef, new: &TableDef) -> Vec<&'a ColumnDef> {
    old.columns.iter().filter(|o| !new.columns.iter().any(|n| n.orig.as_deref() == Some(o.name.as_str()))).collect()
}

/// The retained columns' order changed.
fn order_changed(old: &TableDef, new: &TableDef) -> bool {
    let kept_new: Vec<&str> = new.columns.iter().filter_map(|c| c.orig.as_deref()).collect();
    let kept_old: Vec<&str> = old.columns.iter().map(|c| c.name.as_str()).filter(|n| kept_new.contains(n)).collect();
    kept_new != kept_old
}

fn server_alter(d: &Dialect, old: &TableDef, new: &TableDef, p: &mut DdlPlan) {
    let k = d.kind;
    let table = qualified(d, old, &old.name);
    let alter = |rest: String| format!("ALTER TABLE {table} {rest}");
    let old_pk = old.pk_columns();
    let new_pk: Vec<String> = new.columns.iter().filter(|c| c.pk).map(|c| c.name.clone()).collect();
    // the new key by old names where the columns are kept (a rename alone doesn't change the key)
    let new_pk_by_orig: Vec<String> = new.columns.iter().filter(|c| c.pk).map(|c| c.orig.clone().unwrap_or_default()).collect();
    let pk_changed = old_pk != new_pk_by_orig;
    let fk_gone: Vec<&FkDef> = old.fks.iter().filter(|f| !new.fks.contains(f)).collect();
    let fk_new: Vec<&FkDef> = new.fks.iter().filter(|f| !old.fks.contains(f)).collect();
    let ix_gone: Vec<&IndexDef> = old.indexes.iter().filter(|i| !new.indexes.contains(i)).collect();
    let ix_new: Vec<&IndexDef> = new.indexes.iter().filter(|i| !old.indexes.contains(i)).collect();
    let gone = dropped(old, new);

    for f in &fk_gone {
        p.stmts.push(match k {
            DriverKind::MySql => alter(format!("DROP FOREIGN KEY {}", q(k, &f.name))),
            _ => alter(format!("DROP CONSTRAINT {}", q(k, &f.name))),
        });
    }
    for i in &ix_gone {
        p.stmts.push(if i.constraint && k != DriverKind::MySql { alter(format!("DROP CONSTRAINT {}", q(k, &i.name))) } else { drop_index_sql(d, old, &i.name) });
    }
    if pk_changed && !old_pk.is_empty() && k != DriverKind::MySql {
        if old.pk_name.is_empty() {
            p.errors.push(t!("Non trovo il nome del vincolo di chiave primaria da sostituire.").into());
        } else {
            p.stmts.push(alter(format!("DROP CONSTRAINT {}", q(k, &old.pk_name))));
        }
    }
    if k != DriverKind::MySql {
        for c in &gone {
            p.warnings.push(tf!("La colonna «{colonna}» viene eliminata con tutti i suoi dati.", colonna = c.name));
            if k == DriverKind::SqlServer {
                p.stmts.push(mssql_drop_default(d, old, &c.name));
            }
            p.stmts.push(alter(format!("DROP COLUMN {}", q(k, &c.name))));
        }
    }

    if k == DriverKind::MySql {
        mysql_columns(d, old, new, p);
    } else {
        if order_changed(old, new) {
            p.notes.push(format!("{}.", d.reorder_note()));
        }
        for c in &new.columns {
            let Some(o) = kept(old, c) else { continue };
            column_warnings(o, c, &mut p.warnings);
            let col = q(k, &c.name);
            if c.name != o.name {
                p.stmts.push(match k {
                    DriverKind::SqlServer => format!("EXEC sp_rename {}, {}, N'COLUMN'", text_lit(k, &format!("{}.{}", dotted(old, &old.name), o.name)), text_lit(k, &c.name)),
                    _ => alter(format!("RENAME COLUMN {} TO {col}", q(k, &o.name))),
                });
            }
            if k == DriverKind::Postgres {
                if !same_type(&o.data_type, &c.data_type) {
                    p.stmts.push(alter(format!("ALTER COLUMN {col} TYPE {} USING {col}::{}", c.data_type.trim(), c.data_type.trim())));
                }
                if c.not_null != o.not_null && !c.pk {
                    if fills_nulls(o, c) {
                        p.stmts.push(fill_nulls_sql(d, old, &c.name, &c.default));
                    }
                    p.stmts.push(alter(format!("ALTER COLUMN {col} {} NOT NULL", if c.not_null { "SET" } else { "DROP" })));
                }
                let serial = o.default.contains("nextval");
                if c.auto_inc != o.auto_inc {
                    if c.auto_inc {
                        p.stmts.push(alter(format!("ALTER COLUMN {col} ADD GENERATED BY DEFAULT AS IDENTITY")));
                    } else if serial {
                        p.stmts.push(alter(format!("ALTER COLUMN {col} DROP DEFAULT")));
                    } else {
                        p.stmts.push(alter(format!("ALTER COLUMN {col} DROP IDENTITY IF EXISTS")));
                    }
                }
                if c.default.trim() != o.default.trim() && !c.auto_inc && !serial {
                    p.stmts.push(if c.default.trim().is_empty() {
                        alter(format!("ALTER COLUMN {col} DROP DEFAULT"))
                    } else {
                        alter(format!("ALTER COLUMN {col} SET DEFAULT {}", c.default.trim()))
                    });
                }
                if c.comment != o.comment {
                    let v = if c.comment.is_empty() { "NULL".to_string() } else { text_lit(k, &c.comment) };
                    p.stmts.push(format!("COMMENT ON COLUMN {table}.{col} IS {v}"));
                }
            } else {
                // SQL Server
                if c.auto_inc != o.auto_inc {
                    p.errors.push(tf!("SQL Server non permette di aggiungere o togliere IDENTITY a una colonna esistente («{colonna}»): crea una nuova colonna.", colonna = c.name));
                }
                if !same_type(&o.data_type, &c.data_type) || c.not_null != o.not_null {
                    if fills_nulls(o, c) {
                        p.stmts.push(fill_nulls_sql(d, old, &c.name, &c.default));
                    }
                    p.stmts.push(alter(format!("ALTER COLUMN {col} {} {}", c.data_type.trim(), if c.not_null || c.pk { "NOT NULL" } else { "NULL" })));
                }
                if c.default.trim() != o.default.trim() {
                    p.stmts.push(mssql_drop_default(d, old, &c.name));
                    if !c.default.trim().is_empty() {
                        p.stmts.push(alter(format!("ADD DEFAULT ({}) FOR {col}", c.default.trim())));
                    }
                }
                if c.comment != o.comment {
                    p.stmts.extend(mssql_comment(old, Some(&c.name), &c.comment, !o.comment.is_empty()));
                }
            }
        }
        for c in new.columns.iter().filter(|c| c.orig.is_none()) {
            if c.not_null && c.default.trim().is_empty() && !c.auto_inc {
                p.warnings.push(tf!("La nuova colonna «{colonna}» è obbligatoria senza valore predefinito: se la tabella ha già righe l'aggiunta fallisce.", colonna = c.name));
            }
            let def = column_sql(d, new, c);
            p.stmts.push(match k {
                DriverKind::SqlServer => alter(format!("ADD {def}")),
                _ => alter(format!("ADD COLUMN {def}")),
            });
            if k == DriverKind::Postgres && !c.comment.is_empty() {
                p.stmts.push(format!("COMMENT ON COLUMN {table}.{} IS {}", q(k, &c.name), text_lit(k, &c.comment)));
            }
            if k == DriverKind::SqlServer && !c.comment.is_empty() {
                p.stmts.extend(mssql_comment(old, Some(&c.name), &c.comment, false));
            }
        }
        if pk_changed && !new_pk.is_empty() {
            let base = if new.name.is_empty() { old.name.clone() } else { new.name.clone() };
            let name = if old_pk.is_empty() && !new.pk_name.is_empty() { new.pk_name.clone() } else { format!("{base}_pkey") };
            p.stmts.push(alter(format!("ADD CONSTRAINT {} PRIMARY KEY ({})", q(k, &name), qlist(k, &new_pk))));
        }
    }

    for i in &ix_new {
        p.stmts.push(index_sql(d, old, i));
    }
    for f in &fk_new {
        let cname = if f.name.is_empty() { String::new() } else { format!("CONSTRAINT {} ", q(k, &f.name)) };
        p.stmts.push(alter(format!("ADD {cname}{}", fk_clause(d, old, f))));
    }
    // table options and comment
    match k {
        DriverKind::MySql => {
            let mut opts = Vec::new();
            if new.engine.trim() != old.engine.trim() && !new.engine.trim().is_empty() {
                opts.push(format!("ENGINE={}", ident_word(&new.engine)));
            }
            if (new.charset.trim() != old.charset.trim() || new.collation.trim() != old.collation.trim()) && !new.charset.trim().is_empty() {
                let mut s = format!("DEFAULT CHARSET={}", ident_word(&new.charset));
                if !new.collation.trim().is_empty() {
                    s.push_str(&format!(" COLLATE={}", ident_word(&new.collation)));
                }
                opts.push(s);
            }
            if new.comment != old.comment {
                opts.push(format!("COMMENT={}", text_lit(k, &new.comment)));
            }
            if !opts.is_empty() {
                p.stmts.push(alter(opts.join(" ")));
            }
        }
        DriverKind::Postgres if new.comment != old.comment => {
            let v = if new.comment.is_empty() { "NULL".to_string() } else { text_lit(k, &new.comment) };
            p.stmts.push(format!("COMMENT ON TABLE {table} IS {v}"));
        }
        DriverKind::SqlServer if new.comment != old.comment => p.stmts.extend(mssql_comment(old, None, &new.comment, !old.comment.is_empty())),
        _ => {}
    }
}

/// MySQL/MariaDB: every column change in one ALTER TABLE (CHANGE COLUMN with the whole
/// definition and, when the order changed, its place), together with the primary key.
fn mysql_columns(d: &Dialect, old: &TableDef, new: &TableDef, p: &mut DdlPlan) {
    let k = d.kind;
    let table = qualified(d, old, &old.name);
    let mut clauses: Vec<String> = Vec::new();
    let reorder = order_changed(old, new);
    let old_pk = old.pk_columns();
    let new_pk: Vec<String> = new.columns.iter().filter(|c| c.pk).map(|c| c.name.clone()).collect();
    let new_pk_by_orig: Vec<String> = new.columns.iter().filter(|c| c.pk).map(|c| c.orig.clone().unwrap_or_default()).collect();
    let pk_changed = old_pk != new_pk_by_orig;
    for c in dropped(old, new) {
        p.warnings.push(tf!("La colonna «{colonna}» viene eliminata con tutti i suoi dati.", colonna = c.name));
        clauses.push(format!("DROP COLUMN {}", q(k, &c.name)));
    }
    let mut prev: Option<String> = None;
    for c in &new.columns {
        let place = match &prev {
            None => " FIRST".to_string(),
            Some(pn) => format!(" AFTER {}", q(k, pn)),
        };
        match kept(old, c) {
            None => {
                if c.not_null && c.default.trim().is_empty() && !c.auto_inc {
                    p.warnings.push(tf!("La nuova colonna «{colonna}» è obbligatoria senza valore predefinito: le righe esistenti ricevono il valore vuoto del tipo.", colonna = c.name));
                }
                clauses.push(format!("ADD COLUMN {}{place}", column_sql(d, new, c)));
            }
            Some(o) => {
                column_warnings(o, c, &mut p.warnings);
                if fills_nulls(o, c) {
                    p.stmts.push(fill_nulls_sql(d, old, &o.name, &c.default));
                }
                let changed = o.name != c.name || !same_type(&o.data_type, &c.data_type) || o.not_null != c.not_null || o.default.trim() != c.default.trim() || o.auto_inc != c.auto_inc || o.comment != c.comment;
                if changed || reorder {
                    let pos = if reorder { place.clone() } else { String::new() };
                    clauses.push(format!("CHANGE COLUMN {} {}{pos}", q(k, &o.name), column_sql(d, new, c)));
                }
            }
        }
        prev = Some(c.name.clone());
    }
    if pk_changed {
        if !old_pk.is_empty() {
            clauses.insert(0, "DROP PRIMARY KEY".into());
        }
        if !new_pk.is_empty() {
            clauses.push(format!("ADD PRIMARY KEY ({})", qlist(k, &new_pk)));
        }
    }
    if !clauses.is_empty() {
        p.stmts.push(format!("ALTER TABLE {table} {}", clauses.join(", ")));
    }
}

// ------------------------------------------------------------------------------------- SQLite

fn sqlite_alter(d: &Dialect, old: &TableDef, new: &TableDef, p: &mut DdlPlan) {
    let k = d.kind;
    let gone = dropped(old, new);
    for c in &gone {
        p.warnings.push(tf!("La colonna «{colonna}» viene eliminata con tutti i suoi dati.", colonna = c.name));
    }
    let mut simple = !order_changed(old, new) && old.fks == new.fks && new.name == old.name;
    let mut stmts: Vec<String> = Vec::new();
    let table = qualified(d, old, &old.name);
    for c in &gone {
        let used = old.indexes.iter().any(|i| i.columns.contains(&c.name)) || old.fks.iter().any(|f| f.columns.contains(&c.name));
        if c.pk || used || !d.at_least((3, 35, 0)) {
            simple = false;
        } else {
            stmts.push(format!("ALTER TABLE {table} DROP COLUMN {}", q(k, &c.name)));
        }
    }
    for c in &new.columns {
        match kept(old, c) {
            Some(o) => {
                column_warnings(o, c, &mut p.warnings);
                let mut same = o.clone();
                same.name = c.name.clone();
                same.orig = c.orig.clone();
                let mut cmp = c.clone();
                cmp.orig = c.orig.clone();
                if same.data_type != cmp.data_type || same.not_null != cmp.not_null || same.default != cmp.default || same.pk != cmp.pk || same.auto_inc != cmp.auto_inc {
                    simple = false;
                } else if o.name != c.name {
                    if d.at_least((3, 25, 0)) {
                        stmts.push(format!("ALTER TABLE {table} RENAME COLUMN {} TO {}", q(k, &o.name), q(k, &c.name)));
                    } else {
                        simple = false;
                    }
                }
            }
            None => {
                // ADD COLUMN can't add a key, a NOT NULL without default, or an expression default
                let dflt = c.default.trim();
                let expr_default = !dflt.is_empty() && !(dflt.starts_with('\'') || dflt.parse::<f64>().is_ok() || dflt.eq_ignore_ascii_case("null"));
                if c.pk || c.auto_inc || (c.not_null && dflt.is_empty()) || expr_default {
                    simple = false;
                } else {
                    stmts.push(format!("ALTER TABLE {table} ADD COLUMN {}", column_sql(d, new, c)));
                }
            }
        }
    }
    let ix_gone: Vec<&IndexDef> = old.indexes.iter().filter(|i| !new.indexes.contains(i)).collect();
    let ix_new: Vec<&IndexDef> = new.indexes.iter().filter(|i| !old.indexes.contains(i)).collect();
    // a UNIQUE constraint's index can't be dropped on its own
    if ix_gone.iter().any(|i| i.constraint) {
        simple = false;
    }
    if simple {
        let mut s: Vec<String> = ix_gone.iter().map(|i| drop_index_sql(d, old, &i.name)).collect();
        s.extend(stmts);
        s.extend(ix_new.iter().map(|i| index_sql(d, old, i)));
        p.stmts = s;
        return;
    }
    sqlite_rebuild(d, old, new, p);
}

/// The standard SQLite rebuild: new table, copy of the data, drop, rename, indexes and triggers
/// again, with foreign key enforcement off around it (checked before committing).
fn sqlite_rebuild(d: &Dialect, old: &TableDef, new: &TableDef, p: &mut DdlPlan) {
    let k = d.kind;
    p.rebuild = true;
    p.transactional = true;
    let target = if new.name.is_empty() { old.name.clone() } else { new.name.clone() };
    p.notes.push(tf!(
        "SQLite non può fare queste modifiche con ALTER TABLE: la tabella «{nome}» verrà ricostruita (nuova tabella, copia dei dati, eliminazione della vecchia, cambio di nome), tutto in una transazione.",
        nome = old.name,
    ));
    let tmp = format!("_dbnova_nuova_{target}");
    p.pre.push("PRAGMA foreign_keys = OFF".into());
    // the rename at the end must not re-check views that use the table while it is missing
    p.pre.push("PRAGMA legacy_alter_table = ON".into());
    let mut st = create_table_named(d, new, &tmp, false);
    let pairs: Vec<(&ColumnDef, &ColumnDef)> = new.columns.iter().filter_map(|c| kept(old, c).map(|o| (c, o))).collect();
    if !pairs.is_empty() {
        let to = pairs.iter().map(|(c, _)| q(k, &c.name)).collect::<Vec<_>>().join(", ");
        // a column that becomes NOT NULL with a default: the empty values get the default
        let from = pairs.iter().map(|(c, o)| if fills_nulls(o, c) { format!("COALESCE({}, {})", q(k, &o.name), c.default.trim()) } else { q(k, &o.name) }).collect::<Vec<_>>().join(", ");
        st.push(format!("INSERT INTO {} ({to}) SELECT {from} FROM {}", q(k, &tmp), q(k, &old.name)));
    }
    st.push(format!("DROP TABLE {}", q(k, &old.name)));
    st.push(format!("ALTER TABLE {} RENAME TO {}", q(k, &tmp), q(k, &target)));
    let mut renamed = new.clone();
    renamed.name = target.clone();
    for i in &new.indexes {
        st.push(index_sql(d, &renamed, i));
    }
    if !old.triggers.is_empty() {
        p.notes.push(t!("I trigger della tabella vengono ricreati dopo la ricostruzione.").into());
        st.extend(old.triggers.iter().cloned());
    }
    p.stmts = st;
    p.post.push("PRAGMA legacy_alter_table = OFF".into());
    p.post.push("PRAGMA foreign_keys = ON".into());
}

// ------------------------------------------------------------------------------------- other objects

pub fn rename_table_stmts(d: &Dialect, t: &TableDef, new_name: &str) -> Vec<String> {
    let k = d.kind;
    match k {
        DriverKind::MySql => vec![format!("RENAME TABLE {} TO {}", qualified(d, t, &t.name), qualified(d, t, new_name))],
        DriverKind::SqlServer => vec![format!("EXEC sp_rename {}, {}", text_lit(k, &dotted(t, &t.name)), text_lit(k, new_name))],
        _ => vec![format!("ALTER TABLE {} RENAME TO {}", qualified(d, t, &t.name), q(k, new_name))],
    }
}

pub fn rename_table(d: &Dialect, t: &TableDef, new_name: &str) -> DdlPlan {
    let mut p = DdlPlan::simple(d.kind, rename_table_stmts(d, t, new_name));
    if new_name.trim().is_empty() {
        p.errors.push(t!("Scrivi il nuovo nome.").into());
    }
    p.notes.push(t!("Viste, procedure e query salvate che usano il vecchio nome smettono di funzionare.").into());
    p
}

pub fn drop_table(d: &Dialect, t: &TableDef) -> DdlPlan {
    let mut p = DdlPlan::simple(d.kind, vec![format!("DROP TABLE {}", qualified(d, t, &t.name))]);
    p.warnings.push(tf!("La tabella «{nome}» viene eliminata con tutti i suoi dati, indici e vincoli.", nome = t.name));
    p
}

pub fn truncate_table(d: &Dialect, t: &TableDef) -> DdlPlan {
    let s = match d.kind {
        // SQLite has no TRUNCATE: DELETE without WHERE does the same
        DriverKind::Sqlite => format!("DELETE FROM {}", qualified(d, t, &t.name)),
        _ => format!("TRUNCATE TABLE {}", qualified(d, t, &t.name)),
    };
    let mut p = DdlPlan::simple(d.kind, vec![s]);
    p.warnings.push(tf!("Tutte le righe di «{nome}» vengono eliminate.", nome = t.name));
    if d.kind == DriverKind::SqlServer {
        p.notes.push(t!("SQL Server non svuota con TRUNCATE una tabella a cui puntano chiavi esterne.").into());
    }
    p
}

/// "Duplica struttura": the same columns, key and indexes under a new name (indexes get new
/// names, as in some databases their names are unique in the schema), optionally with the rows.
pub fn duplicate_table(d: &Dialect, t: &TableDef, new_name: &str, with_data: bool) -> DdlPlan {
    let mut copy = t.clone();
    copy.name = new_name.to_string();
    copy.pk_name = if t.pk_name.is_empty() { String::new() } else { format!("{new_name}_pkey") };
    copy.fks.clear();
    for (i, ix) in copy.indexes.iter_mut().enumerate() {
        ix.name = format!("{new_name}_idx{}", i + 1);
    }
    let mut p = create_table_plan(d, &copy);
    if with_data {
        let cols = qlist(d.kind, &t.columns.iter().map(|c| c.name.clone()).collect::<Vec<_>>());
        let identity = d.kind == DriverKind::SqlServer && t.columns.iter().any(|c| c.auto_inc);
        let target = qualified(d, &copy, new_name);
        if identity {
            p.stmts.push(format!("SET IDENTITY_INSERT {target} ON"));
        }
        p.stmts.push(format!("INSERT INTO {target} ({cols}) SELECT {cols} FROM {}", qualified(d, t, &t.name)));
        if identity {
            p.stmts.push(format!("SET IDENTITY_INSERT {target} OFF"));
        }
    }
    if !t.fks.is_empty() {
        p.notes.push(t!("Le chiavi esterne non vengono copiate: aggiungile dall'editor della nuova tabella se servono.").into());
    }
    if new_name.trim().is_empty() {
        p.errors.push(t!("Scrivi il nome della nuova tabella.").into());
    }
    p
}

fn holder(d: &Dialect, container: &str, name: &str) -> TableDef {
    TableDef {
        schema: if d.supports_schemas() { container.into() } else { String::new() },
        db: if d.kind == DriverKind::MySql { container.into() } else { String::new() },
        name: name.into(),
        ..Default::default()
    }
}

/// Views: `container` is the schema (PostgreSQL, SQL Server) or database (MySQL).
pub fn create_view(d: &Dialect, container: &str, name: &str, select: &str) -> DdlPlan {
    let t = holder(d, container, name);
    let body = select.trim().trim_end_matches(';').trim();
    let mut p = DdlPlan::simple(d.kind, vec![format!("CREATE VIEW {} AS\n{body}", qualified(d, &t, name))]);
    if name.trim().is_empty() {
        p.errors.push(t!("Scrivi il nome della vista.").into());
    }
    if body.is_empty() {
        p.errors.push(t!("Scrivi la query (SELECT …) della vista.").into());
    }
    p
}

/// The statement that replaces a view's query, to edit in the SQL editor.
pub fn replace_view_sql(d: &Dialect, container: &str, name: &str, select: &str) -> String {
    let t = holder(d, container, name);
    let qn = qualified(d, &t, name);
    let body = select.trim().trim_end_matches(';').trim();
    match d.kind {
        DriverKind::SqlServer => format!("ALTER VIEW {qn} AS\n{body};\n"),
        DriverKind::Sqlite => format!("DROP VIEW {qn};\nCREATE VIEW {qn} AS\n{body};\n"),
        _ => format!("CREATE OR REPLACE VIEW {qn} AS\n{body};\n"),
    }
}

pub fn drop_view(d: &Dialect, container: &str, name: &str) -> DdlPlan {
    let t = holder(d, container, name);
    let mut p = DdlPlan::simple(d.kind, vec![format!("DROP VIEW {}", qualified(d, &t, name))]);
    p.warnings.push(tf!("La vista «{nome}» viene eliminata (i dati delle tabelle restano).", nome = name));
    p
}

pub fn create_schema(d: &Dialect, name: &str) -> DdlPlan {
    let mut p = DdlPlan::simple(d.kind, vec![format!("CREATE SCHEMA {}", q(d.kind, name))]);
    if name.trim().is_empty() {
        p.errors.push(t!("Scrivi il nome dello schema.").into());
    }
    p
}

pub fn drop_schema(d: &Dialect, name: &str) -> DdlPlan {
    // without CASCADE a schema that still holds objects is refused by the database
    let mut p = DdlPlan::simple(d.kind, vec![format!("DROP SCHEMA {}", q(d.kind, name))]);
    p.warnings.push(tf!("Lo schema «{nome}» viene eliminato. Se contiene ancora tabelle o viste il database rifiuta l'operazione.", nome = name));
    p
}

pub fn drop_database(d: &Dialect, name: &str) -> DdlPlan {
    let mut p = DdlPlan { stmts: vec![format!("DROP DATABASE {}", q(d.kind, name))], transactional: false, admin: true, ..Default::default() };
    p.warnings.push(tf!("Il database «{nome}» viene eliminato con tutte le tabelle e i dati.", nome = name));
    p
}

// ------------------------------------------------------------------------------------- MongoDB

/// A name as a JavaScript string for the mongosh-style commands.
pub fn js(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

fn mongo(db: &str, cmds: Vec<String>) -> DdlPlan {
    // the `use` line is for the preview; the database itself travels as `database`
    let mut stmts = vec![format!("use {db}")];
    stmts.extend(cmds);
    let mut p = DdlPlan { stmts, transactional: false, database: Some(db.to_string()), ..Default::default() };
    if !mongo_db_name_reads_back(db) {
        p.errors.push(tf!(
            "Il nome del database «{nome}» contiene caratteri (spazi, punto e virgola…) che i comandi non rileggono uguali: per sicurezza questa operazione non si fa da Dbnova.",
            nome = db,
        ));
    }
    p
}

/// `use <name>` read by the shell parser gives back exactly `name` (no spaces, no trailing
/// `;`…): a name that doesn't could make a command land on another database.
pub fn mongo_db_name_reads_back(db: &str) -> bool {
    matches!(super::shell::parse(&format!("use {db}")), Ok(super::shell::ShellCmd::Use(n)) if n == db)
}

pub fn mongo_create_collection(db: &str, name: &str) -> DdlPlan {
    let mut p = mongo(db, vec![format!("db.createCollection({})", js(name))]);
    if name.trim().is_empty() {
        p.errors.push(t!("Scrivi il nome della raccolta.").into());
    }
    if db.trim().is_empty() || db.contains([' ', '.', '/', '\\', '"', '$']) {
        p.errors.push(t!("Il nome del database non può essere vuoto né contenere spazi, punti, barre, virgolette o $.").into());
    }
    p
}

pub fn mongo_rename_collection(db: &str, name: &str, new_name: &str) -> DdlPlan {
    let mut p = mongo(db, vec![format!("db.getCollection({}).renameCollection({})", js(name), js(new_name))]);
    if new_name.trim().is_empty() {
        p.errors.push(t!("Scrivi il nuovo nome.").into());
    }
    p
}

pub fn mongo_duplicate_collection(db: &str, name: &str, new_name: &str, with_docs: bool) -> DdlPlan {
    let cmd = if with_docs {
        format!("db.getCollection({}).aggregate([{{ $match: {{}} }}, {{ $out: {} }}])", js(name), js(new_name))
    } else {
        format!("db.createCollection({})", js(new_name))
    };
    let mut p = mongo(db, vec![cmd]);
    p.notes.push(t!("Gli indici (tranne _id) non vengono copiati: aggiungili dalla nuova raccolta se servono.").into());
    if new_name.trim().is_empty() {
        p.errors.push(t!("Scrivi il nome della nuova raccolta.").into());
    }
    p
}

pub fn mongo_empty_collection(db: &str, name: &str) -> DdlPlan {
    let mut p = mongo(db, vec![format!("db.getCollection({}).deleteMany({{}})", js(name))]);
    p.warnings.push(tf!("Tutti i documenti di «{nome}» vengono eliminati (gli indici restano).", nome = name));
    p
}

pub fn mongo_drop_collection(db: &str, name: &str) -> DdlPlan {
    let mut p = mongo(db, vec![format!("db.getCollection({}).drop()", js(name))]);
    p.warnings.push(tf!("La raccolta «{nome}» viene eliminata con tutti i documenti e gli indici.", nome = name));
    p
}

pub fn mongo_drop_database(db: &str) -> DdlPlan {
    let mut p = mongo(db, vec!["db.dropDatabase()".into()]);
    p.warnings.push(tf!("Il database «{nome}» viene eliminato con tutte le raccolte.", nome = db));
    p
}

/// A MongoDB index: fields with 1 / -1, and its options.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MongoIndex {
    pub name: String,
    pub fields: Vec<(String, i32)>,
    pub unique: bool,
    pub sparse: bool,
    /// TTL: documents expire this many seconds after the date in the (single) field
    pub ttl_secs: Option<u64>,
}

pub fn mongo_create_index(db: &str, coll: &str, ix: &MongoIndex) -> DdlPlan {
    let keys = ix.fields.iter().map(|(f, o)| format!("{}: {}", js(f), if *o < 0 { -1 } else { 1 })).collect::<Vec<_>>().join(", ");
    let mut opts = Vec::new();
    if !ix.name.trim().is_empty() {
        opts.push(format!("name: {}", js(ix.name.trim())));
    }
    if ix.unique {
        opts.push("unique: true".into());
    }
    if ix.sparse {
        opts.push("sparse: true".into());
    }
    if let Some(s) = ix.ttl_secs {
        opts.push(format!("expireAfterSeconds: {s}"));
    }
    let mut p = mongo(db, vec![format!("db.getCollection({}).createIndex({{ {keys} }}, {{ {} }})", js(coll), opts.join(", "))]);
    if ix.fields.is_empty() || ix.fields.iter().any(|f| f.0.trim().is_empty()) {
        p.errors.push(t!("Indica almeno un campo (con nome).").into());
    }
    if ix.ttl_secs.is_some() && ix.fields.len() != 1 {
        p.errors.push(t!("Un indice TTL deve avere un solo campo (una data).").into());
    }
    if ix.unique {
        p.notes.push(t!("Se la raccolta ha già valori ripetuti in questi campi, la creazione fallisce.").into());
    }
    p
}

pub fn mongo_drop_index(db: &str, coll: &str, name: &str) -> DdlPlan {
    let mut p = mongo(db, vec![format!("db.getCollection({}).dropIndex({})", js(coll), js(name))]);
    if name == "_id_" {
        p.errors.push(t!("L'indice _id non si può eliminare.").into());
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Names with spaces, quotes, double quotes, backticks and brackets.
    const T: &str = "ordini \"2024\" `x` [y] 'z'";
    const C: &str = "prezzo ']\" `";

    fn table(kind: DriverKind) -> TableDef {
        let (int, text) = match kind {
            DriverKind::Sqlite => ("INTEGER", "TEXT"),
            DriverKind::SqlServer => ("int", "nvarchar(100)"),
            _ => ("integer", "varchar(100)"),
        };
        TableDef {
            schema: if matches!(kind, DriverKind::Postgres | DriverKind::SqlServer) { "vendite".into() } else { String::new() },
            name: T.into(),
            pk_name: "pk_ordini".into(),
            columns: vec![
                ColumnDef { name: "id".into(), orig: Some("id".into()), data_type: int.into(), not_null: true, pk: true, auto_inc: true, ..Default::default() },
                ColumnDef { name: C.into(), orig: Some(C.into()), data_type: text.into(), comment: if kind == DriverKind::Sqlite { String::new() } else { "l'importo \\ netto".into() }, ..Default::default() },
            ],
            indexes: vec![IndexDef { name: "idx prezzo".into(), columns: vec![C.into()], unique: false, constraint: false }],
            fks: vec![FkDef { name: "fk_cliente".into(), columns: vec![C.into()], ref_table: "clienti [it]".into(), ref_columns: vec!["codice".into()], on_delete: "CASCADE".into(), ..Default::default() }],
            ..Default::default()
        }
    }

    fn all() -> Vec<Dialect> {
        [DriverKind::Sqlite, DriverKind::Postgres, DriverKind::MySql, DriverKind::SqlServer].into_iter().map(Dialect::new).collect()
    }

    #[test]
    fn create_quotes_every_name() {
        for d in all() {
            let t = table(d.kind);
            let s = create_table(&d, &t).join(";\n");
            assert!(s.contains(&quote_ident(d.kind, T)), "{:?}: {s}", d.kind);
            assert!(s.contains(&quote_ident(d.kind, C)), "{:?}: {s}", d.kind);
            assert!(s.contains(&quote_ident(d.kind, "idx prezzo")), "{:?}: {s}", d.kind);
            assert!(s.contains(&quote_ident(d.kind, "clienti [it]")) && s.contains("ON DELETE CASCADE"), "{:?}: {s}", d.kind);
            assert!(create_table_plan(&d, &t).errors.is_empty(), "{:?}", d.kind);
        }
        let pg = create_table(&Dialect::new(DriverKind::Postgres), &table(DriverKind::Postgres)).join("\n");
        assert!(pg.contains("\"id\" integer GENERATED BY DEFAULT AS IDENTITY NOT NULL"), "{pg}");
        assert!(pg.contains("CREATE TABLE \"vendite\".\"ordini \"\"2024\"\" `x` [y] 'z'\""), "{pg}");
        assert!(pg.contains("IS E'l''importo \\\\ netto'"), "comments: quotes doubled, backslash safe: {pg}");
        let my = create_table(&Dialect::new(DriverKind::MySql), &table(DriverKind::MySql)).join("\n");
        assert!(my.contains("`id` integer NOT NULL AUTO_INCREMENT") && my.contains("COMMENT 'l''importo \\\\ netto'"), "{my}");
        assert!(my.contains("`ordini \"2024\" ``x`` [y] 'z'`"), "{my}");
        let ms = create_table(&Dialect::new(DriverKind::SqlServer), &table(DriverKind::SqlServer)).join("\n");
        assert!(ms.contains("[id] int IDENTITY(1,1) NOT NULL") && ms.contains("[ordini \"2024\" `x` [y]] 'z']"), "{ms}");
        assert!(ms.contains("@value = N'l''importo \\ netto'"), "{ms}");
        let lite = create_table(&Dialect::new(DriverKind::Sqlite), &table(DriverKind::Sqlite)).join("\n");
        assert!(lite.contains("\"id\" INTEGER PRIMARY KEY AUTOINCREMENT") && !lite.contains("PRIMARY KEY (\"id\")"), "{lite}");
        // old PostgreSQL: serial
        let old = Dialect { version: (9, 6, 0), ..Dialect::new(DriverKind::Postgres) };
        assert!(create_table(&old, &table(DriverKind::Postgres))[0].contains("\"id\" serial NOT NULL"));
    }

    fn changed(kind: DriverKind) -> (TableDef, TableDef) {
        let old = table(kind);
        let mut new = old.clone();
        // rename + type change of the second column, a new column, a dropped index and foreign key, a new index
        new.columns[1].name = "prezzo netto".into();
        new.columns[1].data_type = match kind {
            DriverKind::Sqlite => "REAL".into(),
            DriverKind::SqlServer => "nvarchar(50)".into(),
            _ => "varchar(50)".into(),
        };
        new.columns.push(ColumnDef { name: "nota 'x'".into(), data_type: if kind == DriverKind::Sqlite { "TEXT".into() } else { "varchar(20)".into() }, ..Default::default() });
        new.indexes = vec![IndexDef { name: "idx `nota`".into(), columns: vec!["nota 'x'".into()], unique: true, constraint: false }];
        new.fks.clear();
        (old, new)
    }

    #[test]
    fn changes_for_every_database() {
        for d in all() {
            let (old, new) = changed(d.kind);
            let p = alter_table(&d, &old, &new);
            assert!(p.errors.is_empty(), "{:?}: {:?}", d.kind, p.errors);
            let s = p.script();
            assert!(s.contains(&quote_ident(d.kind, "nota 'x'")), "{:?}: {s}", d.kind);
            assert!(s.contains(&quote_ident(d.kind, "idx `nota`")), "{:?}: {s}", d.kind);
            assert!(!p.warnings.is_empty(), "{:?}: the type change warns", d.kind);
            match d.kind {
                DriverKind::Postgres => {
                    assert!(s.contains("RENAME COLUMN \"prezzo ']\"\" `\" TO \"prezzo netto\""), "{s}");
                    assert!(s.contains("ALTER COLUMN \"prezzo netto\" TYPE varchar(50)"), "{s}");
                    assert!(s.contains("DROP CONSTRAINT \"fk_cliente\"") && s.contains("DROP INDEX \"vendite\".\"idx prezzo\""), "{s}");
                    assert!(p.transactional && s.starts_with("BEGIN;"), "{s}");
                }
                DriverKind::MySql => {
                    assert!(s.contains("CHANGE COLUMN `prezzo ']\" ``` `prezzo netto` varchar(50)"), "{s}");
                    assert!(s.contains("ADD COLUMN `nota 'x'` varchar(20) NULL"), "{s}");
                    assert!(s.contains("DROP FOREIGN KEY `fk_cliente`"), "{s}");
                    assert!(!p.transactional && !p.notes.is_empty(), "MySQL commits each statement");
                }
                DriverKind::SqlServer => {
                    assert!(s.contains("EXEC sp_rename N'vendite.ordini \"2024\" `x` [y] ''z''.prezzo '']\" `', N'prezzo netto', N'COLUMN'"), "{s}");
                    assert!(s.contains("ALTER COLUMN [prezzo netto] nvarchar(50) NULL"), "{s}");
                    assert!(s.contains("ADD [nota 'x'] varchar(20) NULL"), "{s}");
                }
                _ => {
                    // the type change needs a rebuild
                    assert!(p.rebuild && s.contains("PRAGMA foreign_keys = OFF") && s.contains("INSERT INTO"), "{s}");
                }
            }
        }
    }

    /// Every change of the structure on every database, in Italian, in English and with every
    /// translated text between ⟦ ⟧: what runs is the same, only the words around it change.
    #[test]
    fn the_sql_is_the_same_in_every_language() {
        use crate::i18n::{Lang, with_lang};
        // (what, everything of the plan that runs or decides how it runs)
        let all_sql = || {
            let mut out: Vec<(String, String)> = Vec::new();
            let mut add = |what: &str, kind: DriverKind, p: DdlPlan| {
                let s = format!("{:?}|{:?}|{:?}|{:?}|{}|{}|{}\n{}", p.pre, p.stmts, p.post, p.database, p.transactional, p.rebuild, p.admin, p.script_for(kind));
                assert!(!p.is_empty() || !p.errors.is_empty(), "{what} {kind:?}: nothing to compare");
                out.push((format!("{what} {kind:?}"), s));
            };
            let old_pg = Dialect { version: (9, 6, 0), ..Dialect::new(DriverKind::Postgres) };
            let maria = Dialect { version: (10, 6, 0), mariadb: true, ..Dialect::new(DriverKind::MySql) };
            for d in all().into_iter().chain([old_pg, maria]) {
                let k = d.kind;
                let (old, new) = changed(k);
                add("create", k, create_table_plan(&d, &old));
                add("alter", k, alter_table(&d, &old, &new));
                add("alter back", k, alter_table(&d, &new, &old));
                // what changes with the options and the key
                let mut opts = old.clone();
                opts.name = "ordini nuovi".into();
                opts.comment = "nota".into();
                opts.engine = "Aria".into();
                opts.columns[1].not_null = true;
                opts.columns[1].default = "0".into();
                opts.columns[0].auto_inc = false;
                add("options", k, alter_table(&d, &old, &opts));
                // the columns in another order (where it can be changed), and one less
                if d.supports_reorder() {
                    let mut order = old.clone();
                    order.columns.reverse();
                    add("order", k, alter_table(&d, &old, &order));
                }
                let mut less = old.clone();
                less.columns.remove(1);
                less.indexes.clear();
                less.fks.clear();
                add("less", k, alter_table(&d, &old, &less));
                add("rename", k, rename_table(&d, &old, "ordini nuovi"));
                add("drop", k, drop_table(&d, &old));
                add("empty", k, truncate_table(&d, &old));
                add("duplicate", k, duplicate_table(&d, &old, "ordini nuovi", false));
                add("duplicate with data", k, duplicate_table(&d, &old, "ordini nuovi", true));
                add("view", k, create_view(&d, "vendite", "aperti", "SELECT 1"));
                add("drop view", k, drop_view(&d, "vendite", "aperti"));
                add("schema", k, create_schema(&d, "vendite"));
                add("drop schema", k, drop_schema(&d, "vendite"));
                add("drop database", k, drop_database(&d, "vendite"));
            }
            let m = DriverKind::MongoDb;
            let ix = MongoIndex { name: "per_data".into(), fields: vec![("creato".into(), 1)], unique: true, sparse: true, ttl_secs: Some(60) };
            add("collection", m, mongo_create_collection("vendite", "ordini"));
            add("rename", m, mongo_rename_collection("vendite", "ordini", "ordini2"));
            add("duplicate", m, mongo_duplicate_collection("vendite", "ordini", "ordini2", false));
            add("duplicate with data", m, mongo_duplicate_collection("vendite", "ordini", "ordini2", true));
            add("empty", m, mongo_empty_collection("vendite", "ordini"));
            add("drop", m, mongo_drop_collection("vendite", "ordini"));
            add("drop database", m, mongo_drop_database("vendite"));
            add("index", m, mongo_create_index("vendite", "ordini", &ix));
            add("drop index", m, mongo_drop_index("vendite", "ordini", "per_data"));
            out
        };
        let italian = with_lang(Lang::It, all_sql);
        assert_eq!(italian.len(), 6 * 16 - 3 + 9);
        for l in [Lang::En, Lang::Pseudo] {
            for (a, b) in with_lang(l, all_sql).iter().zip(&italian) {
                assert_eq!(a, b, "{l:?}");
                assert!(!a.1.contains('⟦'), "{a:?}");
            }
        }
    }

    #[test]
    fn dropping_and_shrinking_columns_warn() {
        for d in all() {
            let old = table(d.kind);
            let mut new = old.clone();
            new.columns.remove(1);
            new.fks.clear();
            new.indexes.clear();
            let p = alter_table(&d, &old, &new);
            assert!(p.warnings.iter().any(|w| w.contains("eliminata")), "{:?}: {:?}", d.kind, p.warnings);
            if d.kind == DriverKind::Sqlite {
                // the column had an index and a foreign key: the table is rebuilt without it
                assert!(p.rebuild && !p.script().contains(&quote_ident(d.kind, C)), "{}", p.script());
            } else {
                assert!(p.script().contains(&format!("DROP COLUMN {}", quote_ident(d.kind, C))), "{:?}: {}", d.kind, p.script());
            }
        }
        let d = Dialect::new(DriverKind::Postgres);
        let old = table(DriverKind::Postgres);
        let mut shorter = old.clone();
        shorter.columns[1].data_type = "varchar(10)".into();
        assert!(alter_table(&d, &old, &shorter).warnings.iter().any(|w| w.contains("troncati")));
        let mut required = old.clone();
        required.columns[1].not_null = true;
        let p = alter_table(&d, &old, &required);
        assert!(p.warnings.iter().any(|w| w.contains("valore predefinito")), "{:?}", p.warnings);
        assert!(p.script().contains("SET NOT NULL"));
    }

    #[test]
    fn sqlite_uses_alter_when_it_can() {
        let d = Dialect { version: (3, 46, 0), ..Dialect::new(DriverKind::Sqlite) };
        let old = table(DriverKind::Sqlite);
        let mut new = old.clone();
        new.columns[1].name = "nuovo".into();
        let p = alter_table(&d, &old, &new);
        assert!(!p.rebuild && p.script().contains("RENAME COLUMN"), "{}", p.script());
        // before 3.25 a rename needs a rebuild
        let old_lib = Dialect { version: (3, 24, 0), ..d };
        assert!(alter_table(&old_lib, &old, &new).rebuild);
        // a nullable column is added in place
        let mut added = old.clone();
        added.columns.push(ColumnDef { name: "n".into(), data_type: "TEXT".into(), ..Default::default() });
        assert!(!alter_table(&d, &old, &added).rebuild);
        // a NOT NULL one without default can't be: rebuild
        added.columns.last_mut().unwrap().not_null = true;
        assert!(alter_table(&d, &old, &added).rebuild);
    }

    #[test]
    fn invalid_definitions_are_refused() {
        let d = Dialect::new(DriverKind::MySql);
        let mut t = table(DriverKind::MySql);
        t.columns.push(t.columns[0].clone());
        assert!(!create_table_plan(&d, &t).errors.is_empty(), "duplicate column");
        let mut t = table(DriverKind::MySql);
        t.columns[1].auto_inc = true;
        assert!(!create_table_plan(&d, &t).errors.is_empty(), "autoincrement on text");
        let ms = Dialect::new(DriverKind::SqlServer);
        let old = table(DriverKind::SqlServer);
        let mut new = old.clone();
        new.columns[0].auto_inc = false;
        assert!(!alter_table(&ms, &old, &new).errors.is_empty(), "IDENTITY can't be removed");
    }

    #[test]
    fn other_objects() {
        for d in all() {
            let t = table(d.kind);
            assert!(rename_table(&d, &t, "nuovo 'n'").script().contains("nuovo"));
            assert!(drop_table(&d, &t).script().contains("DROP TABLE"));
            let dup = duplicate_table(&d, &t, "copia [1]", true);
            assert!(dup.errors.is_empty(), "{:?}: {:?}", d.kind, dup.errors);
            assert!(dup.script().contains("INSERT INTO") && dup.script().contains(&quote_ident(d.kind, "copia [1]")), "{}", dup.script());
        }
        assert_eq!(truncate_table(&Dialect::new(DriverKind::Sqlite), &table(DriverKind::Sqlite)).stmts[0], format!("DELETE FROM {}", quote_ident(DriverKind::Sqlite, T)));
        assert_eq!(create_view(&Dialect::new(DriverKind::MySql), "shop", "v `1`", "SELECT 1;").stmts[0], "CREATE VIEW `shop`.`v ``1``` AS\nSELECT 1");
        assert!(replace_view_sql(&Dialect::new(DriverKind::SqlServer), "dbo", "v", "SELECT 1").starts_with("ALTER VIEW [dbo].[v]"));
        assert_eq!(create_schema(&Dialect::new(DriverKind::Postgres), "a\"b").stmts[0], "CREATE SCHEMA \"a\"\"b\"");
        assert_eq!(text_lit(DriverKind::SqlServer, "a'b"), "N'a''b'");
        assert_eq!(text_lit(DriverKind::Postgres, "a'b"), "'a''b'");
    }

    /// The database of a MongoDB plan travels as data; names the `use` line wouldn't read back
    /// the same (a name ending in ';' would become another database) are refused.
    #[test]
    fn mongo_plans_carry_the_database() {
        let p = mongo_drop_database("shop");
        assert_eq!(p.database.as_deref(), Some("shop"));
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        for bad in ["shop;", "shop ;", "a b", " shop", "shop\t"] {
            for p in [mongo_drop_database(bad), mongo_drop_collection(bad, "c"), mongo_empty_collection(bad, "c"), mongo_rename_collection(bad, "a", "b"), mongo_drop_index(bad, "c", "i")] {
                assert!(!p.errors.is_empty(), "{bad:?}");
                assert_eq!(p.database.as_deref(), Some(bad));
            }
        }
        for good in ["shop", "dbnova_it", "Vendite-2024", "àccénti"] {
            assert!(mongo_db_name_reads_back(good), "{good}");
        }
    }

    #[test]
    fn mongo_commands() {
        let ix = MongoIndex { name: "per data".into(), fields: vec![("creato".into(), -1)], unique: false, sparse: true, ttl_secs: Some(3600) };
        let p = mongo_create_index("shop", "ordini \"x\"", &ix);
        assert_eq!(p.stmts[1], "db.getCollection(\"ordini \\\"x\\\"\").createIndex({ \"creato\": -1 }, { name: \"per data\", sparse: true, expireAfterSeconds: 3600 })");
        assert!(!mongo_drop_index("shop", "c", "_id_").errors.is_empty(), "never the _id index");
        assert_eq!(mongo_rename_collection("shop", "a", "b").stmts, vec!["use shop", "db.getCollection(\"a\").renameCollection(\"b\")"]);
        assert!(mongo_duplicate_collection("shop", "a", "b", true).stmts[1].contains("$out: \"b\""));
    }

    /// A type that ends the statement or starts a comment (for example a SQL Server user-defined
    /// type name read from the server) never reaches the SQL that runs.
    #[test]
    fn column_types_cannot_add_statements() {
        for (kind, ty) in [
            (DriverKind::SqlServer, "int; DROP TABLE x; --"),
            (DriverKind::SqlServer, "int /* x */"),
            (DriverKind::SqlServer, "varchar(10)) DROP TABLE x ("),
            (DriverKind::SqlServer, "decimal(10,2"),
            (DriverKind::SqlServer, "[dbo].[tipo"),
            (DriverKind::Postgres, "int[;DROP TABLE x]"),
            (DriverKind::Postgres, "text -- commento"),
            (DriverKind::MySql, "enum('a') # x"),
            (DriverKind::MySql, "enum('a\\';DROP TABLE x;')"),
            (DriverKind::Sqlite, "TEXT'"),
        ] {
            let mut t = table(kind);
            t.columns[1].data_type = ty.into();
            let plan = create_table_plan(&Dialect::new(kind), &t);
            assert!(plan.errors.iter().any(|e| e.contains("tipo della colonna")), "{kind:?} {ty}: {:?}", plan.errors);
            let plan = alter_table(&Dialect::new(kind), &table(kind), &t);
            assert!(!plan.errors.is_empty() && plan.stmts.is_empty(), "{kind:?} {ty}");
        }
        for (kind, ty) in [
            (DriverKind::SqlServer, "nvarchar(max)"),
            (DriverKind::SqlServer, "[vendite].[codice;fiscale]]x]"),
            (DriverKind::SqlServer, "decimal(10, 2)"),
            (DriverKind::Postgres, "integer[]"),
            (DriverKind::Postgres, "\"vendite\".\"tipo (a)\""),
            (DriverKind::MySql, "enum('a;b','c(')"),
            (DriverKind::MySql, "set('x','it''s')"),
            (DriverKind::Sqlite, "VARCHAR(20)"),
        ] {
            assert!(type_is_safe(kind, ty), "{kind:?} {ty}");
        }
    }
}
