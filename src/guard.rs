//! What a script would change, read before it is sent: which statements write data or structure,
//! and which are risky enough to ask first (UPDATE / DELETE without WHERE, DROP, TRUNCATE).
//! Comments and strings are skipped, so `-- DELETE FROM x` or `'DROP TABLE'` don't count.

use crate::db::shell::{self, ShellCmd};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Risk {
    /// reads only (SELECT, SHOW, EXPLAIN…)
    Read,
    /// changes data or structure (INSERT, CREATE, ALTER, CALL…)
    Write,
    /// UPDATE or DELETE that touches every row
    NoWhere,
    /// DROP or TRUNCATE
    Destroy,
}

impl Risk {
    pub fn writes(self) -> bool {
        self != Risk::Read
    }
}

/// One statement of the script and what it does.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub text: String,
    pub risk: Risk,
    /// in plain words, for the confirmation window ("UPDATE senza WHERE: cambia tutte le righe")
    pub why: String,
}

/// A word of the statement, outside comments and strings, with its bracket depth.
#[derive(Debug, Clone)]
struct Word {
    w: String,
    depth: i32,
}

/// The words (upper case) and `=` signs outside comments, quoted strings and identifiers.
fn words(sql: &str) -> Vec<Word> {
    let c: Vec<char> = sql.chars().collect();
    let n = c.len();
    let mut out = Vec::new();
    let mut i = 0;
    let mut depth = 0;
    while i < n {
        let ch = c[i];
        // "-- …", and MySQL "# …" (but not SQL Server's #temp tables)
        let hash_comment = ch == '#' && c.get(i + 1).is_none_or(|x| !(x.is_alphanumeric() || *x == '_' || *x == '#'));
        if ch == '-' && i + 1 < n && c[i + 1] == '-' || hash_comment {
            while i < n && c[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if ch == '/' && i + 1 < n && c[i + 1] == '*' {
            i += 2;
            while i < n && !(c[i] == '*' && i + 1 < n && c[i + 1] == '/') {
                i += 1;
            }
            i += 2;
            continue;
        }
        if ch == '\'' || ch == '"' || ch == '`' || ch == '[' {
            let close = if ch == '[' { ']' } else { ch };
            i += 1;
            while i < n {
                if c[i] == '\\' && ch == '\'' && i + 1 < n {
                    i += 2;
                    continue;
                }
                if c[i] == close {
                    if i + 1 < n && c[i + 1] == close && ch != '[' {
                        i += 2;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            i += 1;
            continue;
        }
        if ch == '$' {
            // PostgreSQL $tag$ … $tag$
            let mut j = i + 1;
            while j < n && (c[j].is_alphanumeric() || c[j] == '_') {
                j += 1;
            }
            if j < n && c[j] == '$' {
                let tag: Vec<char> = c[i..=j].to_vec();
                i = j + 1;
                while i < n && !c[i..].starts_with(&tag) {
                    i += 1;
                }
                i += tag.len();
                continue;
            }
        }
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            '=' => out.push(Word { w: "=".into(), depth }),
            _ => {}
        }
        if ch.is_alphabetic() || ch == '_' {
            let s = i;
            while i < n && (c[i].is_alphanumeric() || c[i] == '_') {
                i += 1;
            }
            out.push(Word { w: c[s..i].iter().collect::<String>().to_uppercase(), depth });
            continue;
        }
        i += 1;
    }
    out
}

const READS: &[&str] = &[
    "SELECT", "SHOW", "DESCRIBE", "DESC", "EXPLAIN", "VALUES", "TABLE", "USE", "SET", "BEGIN", "START", "COMMIT", "ROLLBACK", "END", "SAVEPOINT",
    "RELEASE", "FETCH", "DECLARE", "PRAGMA", "WITH", "HELP", "CHECKSUM", "PRINT", "LISTEN", "ANALYZE",
];

/// What one SQL statement does.
pub fn classify(stmt: &str) -> (Risk, String) {
    let ws = words(stmt);
    let Some(first) = ws.first().map(|w| w.w.clone()) else { return (Risk::Read, String::new()) };
    let top = |name: &str| ws.iter().skip(1).any(|w| w.depth <= ws[0].depth && w.w == name);
    let any = |name: &str| ws.iter().any(|w| w.w == name);
    let write = |word: &str| (Risk::Write, tf!("{istruzione}: modifica i dati o la struttura", istruzione = word));
    let read = || (Risk::Read, String::new());
    match first.as_str() {
        "UPDATE" | "DELETE" => {
            if top("WHERE") {
                write(&first)
            } else {
                let why = if first == "UPDATE" { t!("UPDATE senza WHERE: cambia tutte le righe della tabella") } else { t!("DELETE senza WHERE: elimina tutte le righe della tabella") };
                (Risk::NoWhere, why.into())
            }
        }
        "DROP" => (Risk::Destroy, t!("DROP: elimina l'oggetto e tutti i suoi dati").into()),
        "TRUNCATE" => (Risk::Destroy, t!("TRUNCATE: svuota la tabella").into()),
        "WITH" => {
            // a CTE that writes: WITH x AS (DELETE … RETURNING …) SELECT …, or WITH … UPDATE …
            let writes = ws.iter().enumerate().any(|(i, w)| {
                matches!(w.w.as_str(), "DELETE" | "INSERT" | "MERGE") || (w.w == "UPDATE" && (i == 0 || ws[i - 1].w != "FOR" && ws[i - 1].w != "KEY"))
            });
            if writes { (Risk::Write, t!("WITH con INSERT, UPDATE o DELETE: modifica i dati o la struttura").into()) } else { read() }
        }
        "SELECT" => {
            // SELECT … INTO new_table (SQL Server, PostgreSQL), SELECT … INTO OUTFILE (MySQL)
            if ws.iter().any(|w| w.w == "INTO" && w.depth <= ws[0].depth) { write("SELECT … INTO") } else { read() }
        }
        "EXPLAIN" => {
            // EXPLAIN ANALYZE really runs the statement
            if any("ANALYZE") && ws.iter().any(|w| matches!(w.w.as_str(), "INSERT" | "UPDATE" | "DELETE" | "MERGE")) {
                (Risk::Write, t!("EXPLAIN ANALYZE di una modifica: modifica i dati o la struttura").into())
            } else {
                read()
            }
        }
        // PRAGMA name = value changes the database file
        "PRAGMA" => {
            if any("=") { (Risk::Write, t!("PRAGMA con assegnazione: modifica i dati o la struttura").into()) } else { read() }
        }
        "CALL" | "EXEC" | "EXECUTE" | "DO" => (Risk::Write, t!("Chiamata a una procedura: modifica i dati o la struttura").into()),
        w if READS.contains(&w) => read(),
        // INSERT, MERGE, REPLACE, UPSERT, CREATE, ALTER, GRANT, REVOKE, COPY, RENAME, COMMENT,
        // LOAD, VACUUM, REINDEX… and anything not recognised
        w => write(w),
    }
}

/// The statements of a SQL script with what each one does (the same split as when it runs).
pub fn analyze_sql(text: &str) -> Vec<Finding> {
    crate::db::split_sql(text)
        .into_iter()
        .map(|s| {
            let (risk, why) = classify(&s);
            Finding { text: s, risk, why }
        })
        .collect()
}

const MONGO_WRITES: &[&str] = &[
    "insertOne", "insertMany", "insert", "updateOne", "updateMany", "update", "replaceOne", "deleteOne", "deleteMany", "remove", "drop",
    "createIndex", "createIndexes", "dropIndex", "dropIndexes", "findOneAndUpdate", "findOneAndReplace", "findOneAndDelete", "findAndModify",
    "bulkWrite", "renameCollection", "save",
];

const MONGO_WRITE_COMMANDS: &[&str] = &[
    "insert", "update", "delete", "drop", "create", "createIndexes", "dropIndexes", "dropDatabase", "findAndModify", "renameCollection",
    "collMod", "createUser", "dropUser", "updateUser", "grantRolesToUser", "revokeRolesFromUser", "killOp", "shutdown", "compact",
];

fn empty_filter(v: Option<&serde_json::Value>) -> bool {
    match v {
        None | Some(serde_json::Value::Null) => true,
        Some(serde_json::Value::Object(m)) => m.is_empty(),
        _ => false,
    }
}

/// What one mongo-shell command does.
pub fn classify_mongo(stmt: &str) -> (Risk, String) {
    let Ok(cmd) = shell::parse(stmt) else { return (Risk::Read, String::new()) };
    match cmd {
        ShellCmd::Coll { name, calls } => {
            let (m, args) = (&calls[0].0, &calls[0].1);
            match m.as_str() {
                "drop" => (Risk::Destroy, tf!("drop: elimina la raccolta {nome} e tutti i suoi documenti", nome = name)),
                "deleteMany" | "remove" if empty_filter(args.first()) => (Risk::NoWhere, tf!("{metodo} senza filtro: elimina tutti i documenti di {nome}", metodo = m, nome = name)),
                "updateMany" if empty_filter(args.first()) => (Risk::NoWhere, tf!("{metodo} senza filtro: cambia tutti i documenti di {nome}", metodo = m, nome = name)),
                "update" if empty_filter(args.first()) && args.get(2).and_then(|o| o.get("multi")).and_then(|v| v.as_bool()) == Some(true) => {
                    (Risk::NoWhere, tf!("{metodo} senza filtro: cambia tutti i documenti di {nome}", metodo = m, nome = name))
                }
                "aggregate" => {
                    let text = args.first().map(|a| a.to_string()).unwrap_or_default();
                    if text.contains("\"$out\"") || text.contains("\"$merge\"") {
                        (Risk::Write, t!("aggregate con $out o $merge: scrive una raccolta").into())
                    } else {
                        (Risk::Read, String::new())
                    }
                }
                m if MONGO_WRITES.contains(&m) => (Risk::Write, tf!("{metodo}: modifica i documenti", metodo = m)),
                _ => (Risk::Read, String::new()),
            }
        }
        ShellCmd::RunCommand { cmd, .. } => {
            let first = cmd.as_object().and_then(|o| o.keys().next().cloned()).unwrap_or_default();
            match first.as_str() {
                "drop" | "dropDatabase" => (Risk::Destroy, tf!("{comando}: elimina tutti i dati", comando = first)),
                f if MONGO_WRITE_COMMANDS.contains(&f) => (Risk::Write, tf!("comando {comando}: modifica il database", comando = f)),
                _ => (Risk::Read, String::new()),
            }
        }
        _ => (Risk::Read, String::new()),
    }
}

pub fn analyze_mongo(text: &str) -> Vec<Finding> {
    shell::split_statements(text)
        .into_iter()
        .map(|s| {
            let (risk, why) = classify_mongo(&s);
            Finding { text: s, risk, why }
        })
        .collect()
}

/// The statements to confirm before running: the risky ones always, every write on production.
pub fn to_confirm(findings: &[Finding], production: bool) -> Vec<Finding> {
    findings.iter().filter(|f| matches!(f.risk, Risk::NoWhere | Risk::Destroy) || (production && f.risk.writes())).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn risk(s: &str) -> Risk {
        classify(s).0
    }

    #[test]
    fn reads_and_writes() {
        assert_eq!(risk("SELECT * FROM t WHERE a = 1"), Risk::Read);
        assert_eq!(risk("  select 1"), Risk::Read);
        assert_eq!(risk("SHOW TABLES"), Risk::Read);
        assert_eq!(risk("EXPLAIN SELECT 1"), Risk::Read);
        assert_eq!(risk("PRAGMA table_info(t)"), Risk::Read);
        assert_eq!(risk("PRAGMA user_version = 3"), Risk::Write);
        for w in [
            "INSERT INTO t VALUES (1)",
            "MERGE INTO t USING s ON (t.id = s.id) WHEN MATCHED THEN UPDATE SET a = 1",
            "REPLACE INTO t VALUES (1)",
            "UPSERT INTO t VALUES (1)",
            "CREATE TABLE x (a int)",
            "ALTER TABLE t ADD c int",
            "GRANT SELECT ON t TO u",
            "REVOKE SELECT ON t FROM u",
            "COPY t FROM '/tmp/x.csv'",
            "CALL p(1)",
            "EXEC sp_who",
            "SELECT * INTO nuova FROM t",
            "SELECT a INTO OUTFILE '/tmp/x' FROM t",
            "WITH d AS (DELETE FROM t WHERE a = 1 RETURNING *) SELECT * FROM d",
            "WITH x AS (SELECT 1) UPDATE t SET a = 1 WHERE b = 2",
            "EXPLAIN ANALYZE DELETE FROM t WHERE a = 1",
            "VACUUM",
        ] {
            assert_eq!(risk(w), Risk::Write, "{w}");
        }
        // a SELECT … FOR UPDATE only locks; a function call inside a SELECT reads
        assert_eq!(risk("WITH x AS (SELECT 1) SELECT * FROM t FOR UPDATE"), Risk::Read);
        assert_eq!(risk("SELECT (SELECT max(a) FROM t) AS m"), Risk::Read);
    }

    /// What is blocked or asked first never depends on the language, only its words do.
    #[test]
    fn same_risks_in_every_language() {
        use crate::i18n::{with_lang, Lang};
        let sql = "UPDATE t SET a = 1; DELETE FROM t; DROP TABLE t; TRUNCATE TABLE t; INSERT INTO t VALUES (1); WITH d AS (DELETE FROM t RETURNING *) SELECT * FROM d; \
                   EXPLAIN ANALYZE DELETE FROM t; PRAGMA user_version = 3; CALL p(1); SELECT * INTO u FROM t; SELECT 1";
        let mongo = "db.t.drop()\ndb.t.deleteMany({})\ndb.t.updateMany({}, {$set: {a: 1}})\ndb.t.insertOne({a: 1})\ndb.runCommand({dropDatabase: 1})\ndb.runCommand({create: 'x'})\ndb.t.aggregate([{$out: 'x'}])\ndb.t.find({})";
        for all in [|s: &str| analyze_sql(s), |s: &str| analyze_mongo(s)] {
            for text in [sql, mongo] {
                let (it, en) = (with_lang(Lang::It, || all(text)), with_lang(Lang::En, || all(text)));
                assert_eq!(it.len(), en.len());
                for (a, b) in it.iter().zip(&en) {
                    assert_eq!((&a.text, a.risk), (&b.text, b.risk));
                    assert_eq!(a.why.is_empty(), !a.risk.writes(), "{}", a.text);
                    assert!(a.why.is_empty() || a.why != b.why, "not translated: {}", a.why);
                }
            }
        }
        assert_eq!(with_lang(Lang::En, || classify("DELETE FROM t")), (Risk::NoWhere, "DELETE without WHERE: deletes all the rows of the table".into()));
    }

    #[test]
    fn update_and_delete_without_where() {
        assert_eq!(risk("UPDATE t SET a = 1"), Risk::NoWhere);
        assert_eq!(risk("DELETE FROM t"), Risk::NoWhere);
        assert_eq!(risk("UPDATE t SET a = 1 WHERE id = 3"), Risk::Write);
        assert_eq!(risk("delete from t where id in (select id from u)"), Risk::Write);
        // a WHERE inside a sub-query doesn't count for the outer statement
        assert_eq!(risk("UPDATE t SET a = (SELECT b FROM u WHERE u.id = 1)"), Risk::NoWhere);
        assert_eq!(risk("DROP TABLE t"), Risk::Destroy);
        assert_eq!(risk("truncate table t"), Risk::Destroy);
    }

    #[test]
    fn comments_and_strings_are_ignored() {
        assert_eq!(risk("-- DELETE FROM t\nSELECT 1"), Risk::Read);
        assert_eq!(risk("/* DROP TABLE t */ SELECT 'DELETE FROM t'"), Risk::Read);
        assert_eq!(risk("SELECT \"UPDATE\", `DROP` FROM t"), Risk::Read);
        assert_eq!(risk("SELECT $$DROP TABLE t$$"), Risk::Read);
        // a WHERE in a comment or a string doesn't make an UPDATE safe
        assert_eq!(risk("UPDATE t SET a = 'WHERE' -- WHERE id = 1"), Risk::NoWhere);
        assert_eq!(risk("DELETE FROM t /* WHERE id = 1 */"), Risk::NoWhere);
        // MySQL # comments
        assert_eq!(risk("# DROP TABLE t\nSELECT 1"), Risk::Read);
        // SQL Server temporary tables are not comments
        assert_eq!(risk("DELETE FROM #tmp WHERE x = 1"), Risk::Write);
    }

    #[test]
    fn scripts_with_many_statements() {
        let f = analyze_sql("SELECT 1;\nUPDATE t SET a = 1 WHERE id = 2;\nDELETE FROM t;\n-- fine\n");
        assert_eq!(f.iter().map(|x| x.risk).collect::<Vec<_>>(), vec![Risk::Read, Risk::Write, Risk::NoWhere]);
        assert_eq!(to_confirm(&f, false).len(), 1);
        assert_eq!(to_confirm(&f, true).len(), 2, "on production every write is confirmed");
        // a ';' inside a string doesn't split the statement
        let f = analyze_sql("UPDATE t SET a = 'x; DELETE FROM t' WHERE id = 1");
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].risk, Risk::Write);
        assert!(to_confirm(&analyze_sql("SELECT 1; SELECT 2"), true).is_empty());
    }

    #[test]
    fn mongo_commands() {
        let r = |s: &str| classify_mongo(s).0;
        assert_eq!(r("db.clienti.find({})"), Risk::Read);
        assert_eq!(r("show dbs"), Risk::Read);
        assert_eq!(r("db.clienti.insertOne({a: 1})"), Risk::Write);
        assert_eq!(r("db.clienti.updateOne({_id: 1}, {$set: {a: 1}})"), Risk::Write);
        assert_eq!(r("db.clienti.deleteMany({})"), Risk::NoWhere);
        assert_eq!(r("db.clienti.deleteMany({citta: 'Roma'})"), Risk::Write);
        assert_eq!(r("db.clienti.updateMany({}, {$set: {a: 1}})"), Risk::NoWhere);
        assert_eq!(r("db.clienti.drop()"), Risk::Destroy);
        assert_eq!(r("db.runCommand({dropDatabase: 1})"), Risk::Destroy);
        assert_eq!(r("db.runCommand({insert: 'x', documents: []})"), Risk::Write);
        assert_eq!(r("db.clienti.aggregate([{$match: {}}, {$out: 'copia'}])"), Risk::Write);
        assert_eq!(r("db.clienti.aggregate([{$match: {}}])"), Risk::Read);
        let f = analyze_mongo("db.a.find({})\ndb.a.deleteOne({x: 1})");
        assert_eq!(f.iter().map(|x| x.risk).collect::<Vec<_>>(), vec![Risk::Read, Risk::Write]);
    }
}
