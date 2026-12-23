//! Compatibility tests against real servers (Docker containers `dbnova-test-*`).
//! Run with: cargo test -- --ignored --nocapture --test-threads=1

use super::*;
use crate::model::ConnectionConfig;

fn cfg(kind: DriverKind, port: u16, user: &str, pass: &str, db: &str) -> ConnectionConfig {
    ConnectionConfig {
        kind,
        driver_id: match kind {
            DriverKind::Postgres => "postgres",
            DriverKind::MySql => "mysql",
            DriverKind::SqlServer => "sqlserver",
            DriverKind::MongoDb => "mongodb",
            _ => "sqlite",
        }
        .into(),
        host: "127.0.0.1".into(),
        port,
        user: user.into(),
        password: pass.into(),
        database: db.into(),
        connect_timeout_ms: 20_000,
        ..Default::default()
    }
}

/// `prefix`: the navigator path down to where the "tables" folder is (Databases > db [> schema]).
fn sql_roundtrip(c: ConnectionConfig, prefix: Vec<Seg>) {
    let mut s = open(&c).unwrap_or_else(|e| panic!("connect {}:{} -> {e}", c.host, c.port));
    println!("  server: {}", s.version());
    let root = s.children(&[]).expect("root");
    let names: Vec<&str> = root.iter().map(|n| n.seg.name.as_str()).collect();
    assert_eq!(names, vec!["databases", "users", "admin", "sysinfo"], "server folders");
    let users_folder = [Seg::new(NodeKind::Folder, "users")];
    assert!(!s.children(&users_folder).expect("users").is_empty(), "users listed");
    // the dashboard's numbers
    let st = s.stats().expect("stats");
    println!("  dashboard: {st:?}");
    for k in ["sessions_total", "sessions_active", "io_read"] {
        assert!(st.iter().any(|x| x.0 == k), "{k} missing in {st:?}");
    }
    assert!(st.iter().any(|x| x.0.starts_with("tx_")), "transactions missing in {st:?}");
    // every Amministrazione / Informazioni di sistema entry runs
    for folder in ["admin", "sysinfo"] {
        for n in s.children(&[Seg::new(NodeKind::Folder, folder)]).expect(folder) {
            let (_, q) = info_sql(c.kind, &n.seg.name).unwrap_or_else(|| panic!("no query for {}", n.seg.name));
            let r = s.execute(q, 50).unwrap_or_else(|e| panic!("{}: {e}", n.label.text()));
            println!("  {}: {} righe", n.label.text(), r.first().map(|x| x.rows.len()).unwrap_or(0));
        }
    }
    // create a user, see it listed, drop it
    let _ = s.admin(&drop_user_sql(c.kind, if c.kind == DriverKind::MySql { "dbnova_u@%" } else { "dbnova_u" }));
    s.admin(&create_user_sql(c.kind, "dbnova_u", "Pw-it'1234!x", "%", true)).expect("create user");
    let users = s.children(&users_folder).expect("users");
    let node = users.iter().find(|n| n.seg.name.starts_with("dbnova_u")).expect("new user listed").seg.name.clone();
    s.admin(&drop_user_sql(c.kind, &node)).expect("drop user");
    assert!(!s.children(&users_folder).expect("users").iter().any(|n| n.seg.name.starts_with("dbnova_u")), "user dropped");
    // create a database, see it listed, drop it
    let dbs_folder = vec![Seg::new(NodeKind::Folder, "databases")];
    let _ = s.admin(&format!("DROP DATABASE {}", quote_ident(c.kind, "dbnova_new")));
    s.admin(&format!("CREATE DATABASE {}", quote_ident(c.kind, "dbnova_new"))).expect("create database");
    assert!(s.children(&dbs_folder).expect("dbs").iter().any(|n| n.seg.name == "dbnova_new"), "new database listed");
    // a database other than the connection's own can be browsed
    let mut other = dbs_folder.clone();
    other.push(Seg::new(NodeKind::Database, "dbnova_new"));
    s.children(&other).expect("browse the new database");
    s.admin(&format!("DROP DATABASE {}", quote_ident(c.kind, "dbnova_new"))).expect("drop database");
    assert!(!s.children(&dbs_folder).expect("dbs").iter().any(|n| n.seg.name == "dbnova_new"), "dropped");
    // import: a file as a new table, then more rows into it
    let mut imp = prefix.clone();
    imp.push(Seg::new(NodeKind::Folder, "tables"));
    imp.push(Seg::new(NodeKind::Table, "dbnova_imp"));
    let _ = s.execute("DROP TABLE dbnova_imp", 10);
    let d = import::read_text("codice;nome;prezzo\n007;Ann;1.5\n12;O'Neil;2\n", import::ImportFormat::Csv, true).unwrap();
    let msg = s.import(&imp, &d, true).unwrap_or_else(|e| panic!("new table: {e}"));
    println!("  {msg}");
    let more = import::read_text("[{\"NOME\":\"Bea\",\"prezzo\":3,\"extra\":1}]", import::ImportFormat::Json, true).unwrap();
    s.import(&imp, &more, false).expect("import into it");
    let rows = s.open_object(&imp, "", 10).expect("open imported").rows;
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().any(|r| r[0].as_deref() == Some("007")), "leading zero kept: {rows:?}");
    let _ = s.execute("DROP TABLE dbnova_imp", 10);
    let int = if c.kind == DriverKind::SqlServer { "INT" } else { "INT" };
    let text = if c.kind == DriverKind::SqlServer { "NVARCHAR(50)" } else { "VARCHAR(50)" };
    let _ = s.execute("DROP TABLE dbnova_it", 10);
    s.execute(&format!("CREATE TABLE dbnova_it (id {int} NOT NULL PRIMARY KEY, name {text} NOT NULL, n DECIMAL(10,2))"), 10).expect("create");
    s.execute("INSERT INTO dbnova_it (id, name, n) VALUES (1,'a',1.5); INSERT INTO dbnova_it (id, name, n) VALUES (2,'b',NULL); INSERT INTO dbnova_it (id, name, n) VALUES (3,'c',3)", 10).expect("insert");
    let mut path = prefix.clone();
    path.push(Seg::new(NodeKind::Folder, "tables"));
    path.push(Seg::new(NodeKind::Table, "dbnova_it"));
    let folder = s.children(&path[..path.len() - 1]).expect("tables folder");
    assert!(folder.iter().any(|n| n.seg.name.eq_ignore_ascii_case("dbnova_it")), "table listed");
    let cols = s.children(&path).expect("columns");
    assert_eq!(cols.len(), 3);
    let data = s.open_object(&path, "", 200).expect("open");
    assert_eq!(data.rows.len(), 3);
    let filtered = s.open_object(&path, "id > 1", 200).expect("filter");
    assert_eq!(filtered.rows.len(), 2);
    let meta = s.table_meta(&path).expect("meta");
    assert!(meta.columns.iter().any(|c| c.pk && c.name == "id"), "pk found: {:?}", meta.columns);
    let ch = Changes {
        updates: vec![(vec![("id".into(), Some("1".into()))], vec![("name".into(), Some("A'x".into())), ("n".into(), None)])],
        inserts: vec![vec![("id".into(), Some("4".into())), ("name".into(), Some("new".into()))]],
        deletes: vec![vec![("id".into(), Some("2".into()))]],
        ..Default::default()
    };
    s.apply(&path, &ch).expect("apply");
    let after = s.execute("SELECT id, name, n FROM dbnova_it ORDER BY id", 100).expect("select").remove(0);
    assert_eq!(after.rows.len(), 3);
    assert_eq!(after.rows[0][1].as_deref(), Some("A'x"));
    assert_eq!(after.rows[0][2], None);
    assert_eq!(after.rows[2][1].as_deref(), Some("new"));
    // a failing save must leave everything as it was
    let bad = Changes {
        updates: vec![(vec![("id".into(), Some("3".into()))], vec![("name".into(), Some("changed".into()))])],
        inserts: vec![vec![("id".into(), Some("9".into()))]], // name NOT NULL
        deletes: vec![],
        ..Default::default()
    };
    assert!(s.apply(&path, &bad).is_err());
    let again = s.execute("SELECT name FROM dbnova_it WHERE id = 3", 10).expect("select").remove(0);
    assert_eq!(again.rows[0][0].as_deref(), Some("c"), "rolled back");
    s.execute("DROP TABLE dbnova_it", 10).expect("drop");
    println!("  ok");
}

fn mongo_roundtrip(c: ConnectionConfig) {
    let mut s = open(&c).unwrap_or_else(|e| panic!("connect {} -> {e}", c.port));
    println!("  server: {}", s.version());
    let _ = s.execute("use dbnova_it\ndb.people.drop()", 10);
    let r = s
        .execute(
            "use dbnova_it\ndb.people.insertMany([{name: 'Ann', age: 31, city: 'Roma'}, {name: 'Bob', age: 25, city: 'Milano'}, {name: 'Cid', age: 40, city: 'Roma'}])",
            10,
        )
        .expect("insert");
    assert!(r.last().unwrap().message.as_deref().unwrap_or("").contains('3'), "{:?}", r.last().unwrap().message);
    let found = s.execute("use dbnova_it\ndb.people.find({age: {$gt: 26}}).sort({age: -1}).limit(5)", 10).expect("find").pop().unwrap();
    assert_eq!(found.rows.len(), 2);
    let name_col = found.columns.iter().position(|c| c == "name").unwrap();
    assert_eq!(found.rows[0][name_col].as_deref(), Some("Cid"));
    let count = s.execute("use dbnova_it\ndb.people.countDocuments({city: 'Roma'})", 10).expect("count").pop().unwrap();
    assert_eq!(count.rows[0][0].as_deref(), Some("2"));
    let agg = s.execute("use dbnova_it\ndb.people.aggregate([{$group: {_id: '$city', n: {$sum: 1}}}, {$sort: {_id: 1}}])", 10).expect("aggregate").pop().unwrap();
    assert_eq!(agg.rows.len(), 2);
    s.execute("use dbnova_it\ndb.people.updateOne({name: 'Bob'}, {$set: {age: 26}})", 10).expect("update");
    s.execute("use dbnova_it\ndb.people.createIndex({city: 1})", 10).expect("index");
    let dist = s.execute("use dbnova_it\ndb.people.distinct('city')", 10).expect("distinct").pop().unwrap();
    assert_eq!(dist.rows.len(), 2);
    let dbs = s.children(&[]).expect("dbs");
    assert!(dbs.iter().any(|n| n.seg.name == "dbnova_it"), "db listed");
    let db = Seg::new(NodeKind::Database, "dbnova_it");
    let colls = s.children(&[db.clone()]).expect("collections");
    assert!(colls.iter().any(|n| n.seg.name == "people"));
    let coll = Seg::new(NodeKind::Collection, "people");
    let idx = s.children(&[db.clone(), coll.clone(), Seg::new(NodeKind::Folder, "indexes")]).expect("indexes");
    assert!(idx.len() >= 2, "indexes {}", idx.len());
    let path = vec![db, coll];
    let data = s.open_object(&path, "", 200).expect("open");
    assert_eq!(data.rows.len(), 3);
    let filtered = s.open_object(&path, "{city: 'Roma'}", 200).expect("filter");
    assert_eq!(filtered.rows.len(), 2);
    s.table_meta(&path).expect("meta");
    // grid edits: keyed by _id
    let id_col = data.columns.iter().position(|c| c == "_id").unwrap();
    let name_col = data.columns.iter().position(|c| c == "name").unwrap();
    let ann = data.rows.iter().find(|r| r[name_col].as_deref() == Some("Ann")).unwrap();
    let bob = data.rows.iter().find(|r| r[name_col].as_deref() == Some("Bob")).unwrap();
    let ch = Changes {
        updates: vec![(vec![("_id".into(), ann[id_col].clone())], vec![("age".into(), Some("32".into()))])],
        inserts: vec![vec![("name".into(), Some("Dan".into())), ("age".into(), Some("50".into()))]],
        deletes: vec![vec![("_id".into(), bob[id_col].clone())]],
        ..Default::default()
    };
    s.apply(&path, &ch).expect("apply");
    let after = s.execute("use dbnova_it\ndb.people.find({}).sort({name: 1})", 10).expect("after").pop().unwrap();
    let nc = after.columns.iter().position(|c| c == "name").unwrap();
    let ac = after.columns.iter().position(|c| c == "age").unwrap();
    let names: Vec<_> = after.rows.iter().map(|r| r[nc].clone().unwrap_or_default()).collect();
    assert_eq!(names, vec!["Ann", "Cid", "Dan"]);
    assert_eq!(after.rows[0][ac].as_deref(), Some("32"), "age stored as a number");
    s.execute("use dbnova_it\ndb.people.drop()", 10).expect("drop");
    println!("  ok");
}

#[test]
#[ignore]
fn mongo_probe() {
    for port in [37032u16, 37034, 37036, 37040, 27018, 27017] {
        match super::mongo_wire::WireClient::connect("127.0.0.1", port, std::time::Duration::from_secs(5), None) {
            Ok(c) => println!("{port}: wire {} hello {}", c.max_wire, c.hello),
            Err(e) => println!("{port}: ERR {e}"),
        }
    }
}

macro_rules! it {
    ($name:ident, $body:expr) => {
        #[test]
        #[ignore]
        fn $name() {
            println!("{}", stringify!($name));
            $body
        }
    };
}

/// Databases > db [> schema]
fn under(db: &str, schema: Option<&str>) -> Vec<Seg> {
    let mut v = vec![Seg::new(NodeKind::Folder, "databases"), Seg::new(NodeKind::Database, db)];
    if let Some(s) = schema {
        v.push(Seg::new(NodeKind::Schema, s));
    }
    v
}

it!(pg_9_6, sql_roundtrip(cfg(DriverKind::Postgres, 35496, "postgres", "pass", "postgres"), under("postgres", Some("public"))));
it!(pg_17, sql_roundtrip(cfg(DriverKind::Postgres, 35417, "postgres", "pass", "postgres"), under("postgres", Some("public"))));
it!(pg_17_other_database, {
    // a table in a database other than the connection's own, opened and edited through the tree
    let c = cfg(DriverKind::Postgres, 35417, "postgres", "pass", "postgres");
    let mut s = open(&c).unwrap();
    let _ = s.admin("DROP DATABASE dbnova_other");
    s.admin("CREATE DATABASE dbnova_other").unwrap();
    let mut o = cfg(DriverKind::Postgres, 35417, "postgres", "pass", "dbnova_other");
    o.database = "dbnova_other".into();
    open(&o).unwrap().execute("CREATE TABLE t (id int primary key, v text); INSERT INTO t VALUES (1,'a')", 1).unwrap();
    let mut path = under("dbnova_other", Some("public"));
    path.push(Seg::new(NodeKind::Folder, "tables"));
    path.push(Seg::new(NodeKind::Table, "t"));
    assert_eq!(s.open_object(&path, "", 10).unwrap().rows.len(), 1);
    let ch = Changes { updates: vec![(vec![("id".into(), Some("1".into()))], vec![("v".into(), Some("b".into()))])], ..Default::default() };
    s.apply(&path, &ch).unwrap();
    assert_eq!(s.open_object(&path, "", 10).unwrap().rows[0][1].as_deref(), Some("b"));
    s.admin("DROP DATABASE dbnova_other").expect("drop while browsed");
});
/// "Crea nuovo utente" on PostgreSQL sends the password's verifier (SCRAM from 10, md5 on 9.x):
/// the new role logs in with the password itself, and not with another one.
fn pg_user_with_verifier(port: u16) {
    let mut s = open(&cfg(DriverKind::Postgres, port, "postgres", "pass", "postgres")).unwrap();
    let _ = s.admin("DROP ROLE dbnova_v");
    let pw = "Pw-verifier'1!x";
    let v = pg_password_verifier("dbnova_v", pw, s.dialect().version);
    println!("  verifier: {}", if v.starts_with("SCRAM-SHA-256$") { "SCRAM-SHA-256" } else { "md5" });
    s.admin(&create_user_sql(DriverKind::Postgres, "dbnova_v", &v, "", false)).expect("create role");
    let mut u = cfg(DriverKind::Postgres, port, "dbnova_v", pw, "postgres");
    open(&u).unwrap_or_else(|e| panic!("login with the password: {e}"));
    u.password = "sbagliata".into();
    assert!(open(&u).is_err(), "another password is refused");
    s.admin("DROP ROLE dbnova_v").unwrap();
}
it!(pg_17_user_verifier, pg_user_with_verifier(35417));
it!(pg_9_6_user_verifier, pg_user_with_verifier(35496));
it!(mysql_5_7, {
    let mut c = cfg(DriverKind::MySql, 33057, "root", "pass", "");
    open(&c).unwrap().execute("CREATE DATABASE IF NOT EXISTS dbnova_it", 1).unwrap();
    c.database = "dbnova_it".into();
    sql_roundtrip(c, under("dbnova_it", None))
});
it!(mysql_8_4, {
    let mut c = cfg(DriverKind::MySql, 33084, "root", "pass", "");
    open(&c).unwrap().execute("CREATE DATABASE IF NOT EXISTS dbnova_it", 1).unwrap();
    c.database = "dbnova_it".into();
    sql_roundtrip(c, under("dbnova_it", None))
});
it!(mariadb_10_3, {
    let mut c = cfg(DriverKind::MySql, 33103, "root", "pass", "");
    open(&c).unwrap().execute("CREATE DATABASE IF NOT EXISTS dbnova_it", 1).unwrap();
    c.database = "dbnova_it".into();
    sql_roundtrip(c, under("dbnova_it", None))
});
it!(sqlserver_2017, {
    let mut c = cfg(DriverKind::SqlServer, 31417, "sa", "Passw0rd!x", "master");
    c.trust_server_cert = true;
    sql_roundtrip(c, under("master", Some("dbo")))
});
it!(sqlserver_2022, {
    let mut c = cfg(DriverKind::SqlServer, 31422, "sa", "Passw0rd!x", "master");
    c.trust_server_cert = true;
    sql_roundtrip(c, under("master", Some("dbo")))
});
// standard_conforming_strings off (a database owner can set it): a schema and values with \' and '
// must neither run SQL nor touch other rows
it!(pg_17_escaping, {
    let c = cfg(DriverKind::Postgres, 35417, "postgres", "pass", "postgres");
    let mut admin = open(&c).unwrap();
    let _ = admin.admin("DROP DATABASE dbnova_esc");
    admin.admin("CREATE DATABASE dbnova_esc").unwrap();
    admin.execute("ALTER DATABASE dbnova_esc SET standard_conforming_strings = off", 1).unwrap();
    let mut d = cfg(DriverKind::Postgres, 35417, "postgres", "pass", "dbnova_esc");
    d.database = "dbnova_esc".into();
    let mut s = open(&d).unwrap();
    let schema = r"s\' ; DROP TABLE x; --'";
    let q = quote_ident(DriverKind::Postgres, schema);
    s.execute(&format!("CREATE SCHEMA {q}; CREATE TABLE x (id int); CREATE TABLE {q}.t (v text, n int)"), 1).unwrap();
    s.execute(&format!("INSERT INTO {q}.t VALUES ('a', 1), ('b', 2)"), 1).unwrap();
    // expanding the tree: the schema name is a parameter, nothing runs
    let tables = s.children(&under("dbnova_esc", Some(schema)).into_iter().chain([Seg::new(NodeKind::Folder, "tables")]).collect::<Vec<_>>()).unwrap();
    assert_eq!(tables.len(), 1);
    assert!(s.execute("SELECT * FROM x", 1).is_ok(), "x still exists");
    let mut path = under("dbnova_esc", Some(schema));
    path.push(Seg::new(NodeKind::Folder, "tables"));
    path.push(Seg::new(NodeKind::Table, "t"));
    assert!(s.table_meta(&path).is_ok());
    let nasty = r"z\' OR 1=1 --";
    s.apply(&path, &Changes { inserts: vec![vec![("v".into(), Some(nasty.into())), ("n".into(), Some("3".into()))]], ..Default::default() }).unwrap();
    s.apply(&path, &Changes { deletes: vec![vec![("v".into(), Some(nasty.into())), ("n".into(), Some("3".into()))]], ..Default::default() }).unwrap();
    assert_eq!(s.open_object(&path, "", 10).unwrap().rows.len(), 2, "only the nasty row was deleted");
    drop(s);
    admin.admin("DROP DATABASE dbnova_esc").unwrap();
});

// "Annulla" stops the statement on the server and the connection keeps working
it!(pg_17_cancel, super::tests::cancel_roundtrip(cfg(DriverKind::Postgres, 35417, "postgres", "pass", "postgres"), "SELECT pg_sleep(30)", "SELECT 1"));
it!(pg_9_6_cancel, super::tests::cancel_roundtrip(cfg(DriverKind::Postgres, 35496, "postgres", "pass", "postgres"), "SELECT pg_sleep(30)", "SELECT 1"));
// DA SISTEMARE: su MySQL 8.4.13 un BENCHMARK fermato con KILL QUERY risponde 0 senza errore (anche
// col client ufficiale, senza Dbnova), quindi cancel_roundtrip, che si aspetta un errore, fallisce
// pur avendo fermato la query. Usare una query che fermata dà errore ("Query execution was
// interrupted"), come in mysql_tunnel_tls, e controllare MariaDB 10.3 e MySQL 5.7.
it!(mysql_8_4_cancel, super::tests::cancel_roundtrip(cfg(DriverKind::MySql, 33084, "root", "pass", ""), "SELECT BENCHMARK(20000000000, MD5('x'))", "SELECT 1"));
it!(mariadb_10_3_cancel, super::tests::cancel_roundtrip(cfg(DriverKind::MySql, 33103, "root", "pass", ""), "SELECT BENCHMARK(20000000000, MD5('x'))", "SELECT 1"));
/// MySQL / MariaDB through a real SSH server (container `dbnova-test-ssh`, 127.0.0.1:32222, user
/// `prova`) with TLS verified against the database's real name. The database container answers
/// on the SSH server's network as db.example.test and altro.example.test, with the test
/// certificate for db.example.test (tests/data) and `require_secure_transport=ON` (tried with MySQL 5.7,\n/// 8.4 and MariaDB 10.11, one at a time under the same names): a connection
/// without TLS, KILL QUERY's included, is refused by the server itself.
fn mysql_tunnel_tls(mariadb: bool) {
    let mut c = cfg(DriverKind::MySql, 3306, "root", "pass", "");
    c.host = "db.example.test".into();
    c.ssl_mode = "require".into();
    c.ca_file = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/test-ca.pem").into();
    c.ssh = crate::model::SshTunnel { enabled: true, host: "127.0.0.1".into(), port: 32222, user: "prova".into(), secret: "Prova-ssh-1".into(), ..Default::default() };
    // the SSH server's key, accepted as the person would at the first connection
    match open_checked(&c) {
        Err(OpenError { ssh_key: Some(k), .. }) => c.ssh.host_key = Some(k.fingerprint),
        Err(e) => panic!("tunnel: {}", e.text),
        Ok(_) => {}
    }
    let mut s = open(&c).unwrap_or_else(|e| panic!("through the tunnel: {e}"));
    let v = s.version();
    println!("  server: {v}");
    assert_eq!(v.to_lowercase().contains("mariadb"), mariadb, "{v}");
    let r = s.execute("SHOW SESSION STATUS LIKE 'Ssl_cipher'", 5).unwrap();
    let cipher = r[0].rows[0][1].clone().unwrap_or_default();
    println!("  TLS: {cipher}");
    assert!(!cipher.is_empty(), "the login's connection is encrypted");
    assert!(!s.plain_fallback());
    drop(s);
    // "Annulla": KILL QUERY on a second connection through the same tunnel (refused without TLS).
    // A query that ends with an error when stopped (MySQL 8.4 answers 0 to a stopped BENCHMARK)
    let long = "SELECT COUNT(*) FROM information_schema.COLLATIONS a, information_schema.COLLATIONS b, information_schema.COLLATIONS c, information_schema.COLLATIONS d";
    super::tests::cancel_roundtrip(c.clone(), long, "SELECT 1");
    // "Se disponibile" through the tunnel: TLS too
    let mut prefer = c.clone();
    prefer.ssl_mode = "prefer".into();
    let mut s = open(&prefer).unwrap();
    assert!(!s.plain_fallback());
    assert!(!s.execute("SHOW SESSION STATUS LIKE 'Ssl_cipher'", 5).unwrap()[0].rows[0][1].clone().unwrap_or_default().is_empty());
    drop(s);
    // the same server under a name its certificate isn't for: a certificate problem, no login
    let mut other = c.clone();
    other.host = "altro.example.test".into();
    let e = open(&other).err().expect("another name is refused");
    println!("  altro.example.test: {}", e.lines().next().unwrap_or(""));
    assert!(super::tls::is_cert_error(&e), "{e}");
}
it!(mysql_tls_through_tunnel, mysql_tunnel_tls(false));
it!(mariadb_tls_through_tunnel, mysql_tunnel_tls(true));
it!(sqlserver_2022_cancel, {
    let mut c = cfg(DriverKind::SqlServer, 31422, "sa", "Passw0rd!x", "master");
    c.trust_server_cert = true;
    super::tests::cancel_roundtrip(c, "WAITFOR DELAY '00:00:30'", "SELECT 1")
});
it!(mongo_9_0_cancel, {
    let mut s = open(&cfg(DriverKind::MongoDb, 27017, "", "", "")).unwrap();
    s.execute("use dbnova_it\ndb.lenta.insertMany([{a: 1}, {a: 2}, {a: 3}])", 10).unwrap();
    super::tests::cancel_roundtrip(
        cfg(DriverKind::MongoDb, 27017, "", "", "dbnova_it"),
        "db.lenta.find({$where: \"sleep(15000) || true\"})",
        "db.lenta.countDocuments({})",
    );
});
it!(mongo_create_drop_database, {
    let mut s = open(&cfg(DriverKind::MongoDb, 27017, "", "", "")).unwrap();
    s.admin("use dbnova_newdb\ndb.runCommand({create: \"first\"})").expect("create");
    assert!(s.children(&[]).unwrap().iter().any(|n| n.seg.name == "dbnova_newdb"));
    s.admin("use dbnova_newdb\ndb.runCommand({dropDatabase: 1})").expect("drop");
    assert!(!s.children(&[]).unwrap().iter().any(|n| n.seg.name == "dbnova_newdb"));
});
it!(mongo_3_4, mongo_roundtrip(cfg(DriverKind::MongoDb, 37034, "", "", "")));
it!(mongo_3_2, mongo_roundtrip(cfg(DriverKind::MongoDb, 37032, "", "", "")));
it!(mongo_3_6_auth, mongo_roundtrip(cfg(DriverKind::MongoDb, 37036, "root", "pass", "")));
it!(mongo_4_0_auth, mongo_roundtrip(cfg(DriverKind::MongoDb, 37040, "root", "pass", "")));
it!(mongo_4_0_sha1, {
    let mut c = cfg(DriverKind::MongoDb, 37040, "root", "pass", "");
    c.auth_mechanism = "SCRAM-SHA-1".into();
    mongo_roundtrip(c)
});
/// The document views: edit a whole document as JSON, clone it, delete it.
fn mongo_documents(port: u16) {
    let mut s = open(&cfg(DriverKind::MongoDb, port, "", "", "")).unwrap();
    let st = s.stats().expect("dashboard numbers");
    assert!(st.iter().any(|x| x.0 == "sessions_total") && st.iter().any(|x| x.0 == "op_query"), "{st:?}");
    let _ = s.admin("use dbnova_docs\ndb.runCommand({dropDatabase: 1})");
    s.execute("use dbnova_docs\ndb.people.insertOne({_id: 1, name: 'Ann', big: NumberLong('9000000000'), small: NumberLong(5), addr: {city: 'Roma', zip: '00100'}, tags: ['a', 'b']})", 10).unwrap();
    let path = [Seg::new(NodeKind::Database, "dbnova_docs"), Seg::new(NodeKind::Collection, "people")];
    let rs = s.open_object(&path, "", 10).unwrap();
    let doc = rs.documents.as_ref().unwrap()[0].clone();
    assert!(doc.contains("\"$numberLong\": \"5\""), "{doc}");
    // edit: change a nested field and add one, as typed in the editor
    let edited = doc.replace("Roma", "Milano").replace("\"name\": \"Ann\"", "\"name\": \"Anna\", \"since\": ISODate('2020-01-02T00:00:00Z')");
    let id: serde_json::Value = serde_json::from_str::<serde_json::Value>(&doc).unwrap()["_id"].clone();
    s.write_docs(&path, &[DocOp::Replace { id: id.to_string(), doc: edited }]).expect("replace");
    let after = s.open_object(&path, "", 10).unwrap().documents.unwrap()[0].clone();
    assert!(after.contains("Milano") && after.contains("Anna") && after.contains("$date"), "{after}");
    assert!(after.contains("\"$numberLong\": \"5\""), "64-bit integers keep their type: {after}");
    // changing _id is refused
    let e = s.write_docs(&path, &[DocOp::Replace { id: id.to_string(), doc: "{_id: 2, name: 'x'}".into() }]).unwrap_err();
    assert!(e.contains("_id"), "{e}");
    // clone (no _id) and delete
    s.write_docs(&path, &[DocOp::Insert { doc: "{name: 'Copy', addr: {city: 'Roma'}}".into() }]).expect("insert");
    assert_eq!(s.open_object(&path, "", 10).unwrap().rows.len(), 2);
    s.write_docs(&path, &[DocOp::Delete { id: "1".into() }]).expect("delete");
    let left = s.open_object(&path, "", 10).unwrap();
    assert_eq!(left.rows.len(), 1);
    assert!(left.documents.unwrap()[0].contains("Copy"));
    assert!(s.write_docs(&path, &[DocOp::Delete { id: "1".into() }]).is_err(), "deleting twice says it's gone");
    s.admin("use dbnova_docs\ndb.runCommand({dropDatabase: 1})").unwrap();
}
/// Import: a JSON Lines file keeps types; a CSV file reads numbers as numbers.
fn mongo_import(port: u16) {
    let mut s = open(&cfg(DriverKind::MongoDb, port, "", "", "")).unwrap();
    let _ = s.admin("use dbnova_import\ndb.runCommand({dropDatabase: 1})");
    let path = [Seg::new(NodeKind::Database, "dbnova_import"), Seg::new(NodeKind::Collection, "nuova")];
    let d = import::read_text("{\"n\":{\"$numberLong\":\"7\"},\"a\":{\"b\":1}}\n{\"n\":2}\n", import::ImportFormat::JsonLines, true).unwrap();
    assert!(s.import(&path, &d, false).expect("import json").contains("2 documenti"));
    let d = import::read_text("x,y\n1,ciao\n2.5,\n", import::ImportFormat::Csv, true).unwrap();
    s.import(&path, &d, false).expect("import csv");
    let docs = s.open_object(&path, "", 10).unwrap().documents.unwrap();
    assert_eq!(docs.len(), 4);
    assert!(docs[0].contains("\"$numberLong\": \"7\"") && docs[0].contains("\"b\": 1"), "{}", docs[0]);
    assert!(docs[2].contains("\"x\": 1") && !docs[3].contains("\"y\""), "{docs:?}");
    s.admin("use dbnova_import\ndb.runCommand({dropDatabase: 1})").unwrap();
}
it!(mongo_import_4_4, mongo_import(27018));
it!(mongo_import_9_0, mongo_import(27017));
it!(mongo_documents_4_4, mongo_documents(27018));
it!(mongo_documents_9_0, mongo_documents(27017));
it!(mongo_4_4, mongo_roundtrip(cfg(DriverKind::MongoDb, 27018, "", "", "")));
it!(mongo_9_0, mongo_roundtrip(cfg(DriverKind::MongoDb, 27017, "", "", "")));
it!(mongo_url_mode, {
    let mut c = cfg(DriverKind::MongoDb, 0, "", "", "");
    c.use_url = true;
    c.url = "mongodb://root:pass@127.0.0.1:37036/?authSource=admin".into();
    mongo_roundtrip(c)
});

// ------------------------------------------------------------------ structure (0.7.0)

fn count(s: &mut Box<dyn Session>, sql: &str) -> String {
    s.execute(sql, 5).unwrap_or_else(|e| panic!("{sql}: {e}")).remove(0).rows[0][0].clone().unwrap_or_default()
}

/// Tables with awkward names created, changed, renamed, duplicated, emptied and dropped through
/// the structure SQL; views too. `base`: Databases > db [> schema].
fn sql_structure(c: ConnectionConfig, base: Vec<Seg>) {
    let mut s = open(&c).unwrap_or_else(|e| panic!("connect {}:{} -> {e}", c.host, c.port));
    let kind = c.kind;
    let d = s.dialect();
    println!("{kind:?} {:?} mariadb={}", d.version, d.mariadb);
    let schema = base.iter().find(|x| x.kind == NodeKind::Schema).map(|x| x.name.clone()).unwrap_or_default();
    let dbn = base.iter().find(|x| x.kind == NodeKind::Database).map(|x| x.name.clone()).unwrap_or_default();
    let holder = |name: &str| ddl::TableDef {
        schema: schema.clone(),
        db: if kind == DriverKind::MySql { dbn.clone() } else { String::new() },
        name: name.into(),
        ..Default::default()
    };
    let mut folder = base.clone();
    folder.push(Seg::new(NodeKind::Folder, "tables"));
    let at = |name: &str| {
        let mut p = folder.clone();
        p.push(Seg::new(NodeKind::Table, name));
        p
    };
    let parent = "clienti 'p' [1]";
    let child = "ordini \"x\" `y` [z] 'w'";
    let renamed = "ordini rinominati ]\"";
    let copy = "copia `c`";
    let qn = |n: &str| ddl::qualified(&d, &holder(n), n);
    for n in [copy, renamed, child, parent] {
        let _ = s.execute(&format!("DROP TABLE {}", qn(n)), 1);
    }
    let run = |s: &mut Box<dyn Session>, path: &[Seg], plan: &ddl::DdlPlan| {
        assert!(plan.errors.is_empty(), "{:?}", plan.errors);
        s.run_ddl(path, plan).unwrap_or_else(|e| panic!("{e:?}\n{}", plan.script_for(kind)))
    };
    let int = if kind == DriverKind::Sqlite { "INTEGER" } else { "int" };
    let text = |n: u32| if kind == DriverKind::SqlServer { format!("nvarchar({n})") } else { format!("varchar({n})") };
    // parent and child, with a key, an index, a foreign key and comments
    let mut p = holder(parent);
    p.columns = vec![
        ddl::ColumnDef { name: "id".into(), data_type: int.into(), pk: true, not_null: true, auto_inc: true, ..Default::default() },
        ddl::ColumnDef { name: "nome 'n'".into(), data_type: text(50), not_null: true, ..Default::default() },
    ];
    run(&mut s, &folder, &ddl::create_table_plan(&d, &p));
    let mut t = holder(child);
    let note = "prezzo 'lordo' \\ \"x\"";
    t.columns = vec![
        ddl::ColumnDef { name: "id".into(), data_type: int.into(), pk: true, not_null: true, auto_inc: true, ..Default::default() },
        ddl::ColumnDef { name: "cliente id".into(), data_type: int.into(), ..Default::default() },
        ddl::ColumnDef { name: "prezzo ]\"".into(), data_type: "numeric(10,2)".into(), default: "0".into(), comment: note.into(), ..Default::default() },
        ddl::ColumnDef { name: "nota".into(), data_type: text(20), ..Default::default() },
    ];
    t.indexes = vec![ddl::IndexDef { name: "per cliente `i`".into(), columns: vec!["cliente id".into()], ..Default::default() }];
    t.fks = vec![ddl::FkDef { name: "fk cliente 'f'".into(), columns: vec!["cliente id".into()], ref_table: parent.into(), ref_columns: vec!["id".into()], on_delete: "CASCADE".into(), ..Default::default() }];
    t.comment = "tabella 'prova' \\".into();
    if kind == DriverKind::MySql {
        t.engine = "InnoDB".into();
    }
    run(&mut s, &folder, &ddl::create_table_plan(&d, &t));
    let q = |n: &str| quote_ident(kind, n);
    s.execute(&format!("INSERT INTO {} ({}) VALUES ('Anna'), ('Bruno')", qn(parent), q("nome 'n'")), 1).unwrap();
    s.execute(&format!("INSERT INTO {} ({}, {}, {}) VALUES (1, 10.5, 'a'), (2, NULL, NULL)", qn(child), q("cliente id"), q("prezzo ]\""), q("nota")), 1).unwrap();
    let got = s.table_def(&at(child)).expect("read structure");
    assert_eq!(got.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), vec!["id", "cliente id", "prezzo ]\"", "nota"]);
    assert!(got.columns[0].pk && got.columns[0].auto_inc, "{:?}", got.columns[0]);
    assert!(got.columns[2].data_type.contains("10,2"), "{}", got.columns[2].data_type);
    assert!(got.indexes.iter().any(|i| i.name == "per cliente `i`" && i.columns == vec!["cliente id".to_string()]), "{:?}", got.indexes);
    let fk = got.fks.iter().find(|f| f.ref_table == parent).expect("fk read");
    assert_eq!(fk.on_delete, "CASCADE");
    if d.supports_comments() {
        assert_eq!(got.columns[2].comment, note);
        assert_eq!(got.comment, "tabella 'prova' \\");
    }
    // change it: rename + longer type, new NOT NULL column with default, prezzo NOT NULL (the
    // empty value gets the default), index swapped for a unique one
    let mut new = got.clone();
    new.columns[3].name = "nota \"bis\"".into();
    new.columns[3].data_type = text(40);
    new.columns[2].not_null = true;
    new.columns.push(ddl::ColumnDef { name: "attivo".into(), data_type: int.into(), not_null: true, default: "1".into(), ..Default::default() });
    new.indexes = vec![ddl::IndexDef { name: "nota unica".into(), columns: vec!["nota \"bis\"".into()], unique: true, ..Default::default() }];
    let plan = ddl::alter_table(&d, &got, &new);
    println!("{}", plan.script_for(kind));
    run(&mut s, &at(child), &plan);
    let got2 = s.table_def(&at(child)).expect("read after change");
    let names: Vec<&str> = got2.columns.iter().map(|c| c.name.as_str()).collect();
    assert!(names.contains(&"nota \"bis\"") && names.contains(&"attivo") && !names.contains(&"nota"), "{names:?}");
    assert!(got2.columns.iter().find(|c| c.name == "prezzo ]\"").unwrap().not_null);
    assert!(got2.indexes.iter().any(|i| i.name == "nota unica" && i.unique), "{:?}", got2.indexes);
    assert_eq!(count(&mut s, &format!("SELECT COUNT(*) FROM {} WHERE {} = 0 AND {} = 1", qn(child), q("prezzo ]\""), q("attivo"))), "1");
    assert_eq!(count(&mut s, &format!("SELECT COUNT(*) FROM {}", qn(child))), "2");
    // drop a column
    let mut new3 = got2.clone();
    new3.columns.retain(|c| c.name != "attivo");
    let plan = ddl::alter_table(&d, &got2, &new3);
    assert!(plan.warnings.iter().any(|w| w.contains("attivo")));
    run(&mut s, &at(child), &plan);
    // rename, duplicate with data, empty, view
    run(&mut s, &at(child), &ddl::rename_table(&d, &holder(child), renamed));
    let got4 = s.table_def(&at(renamed)).expect("renamed");
    run(&mut s, &folder, &ddl::duplicate_table(&d, &got4, copy, true));
    assert_eq!(count(&mut s, &format!("SELECT COUNT(*) FROM {}", qn(copy))), "2");
    run(&mut s, &at(copy), &ddl::truncate_table(&d, &holder(copy)));
    assert_eq!(count(&mut s, &format!("SELECT COUNT(*) FROM {}", qn(copy))), "0");
    let container = if kind == DriverKind::MySql { dbn.clone() } else { schema.clone() };
    let vname = "vista 'v' \"x\"";
    let mut vfolder = base.clone();
    vfolder.push(Seg::new(NodeKind::Folder, "views"));
    let _ = s.run_ddl(&vfolder, &ddl::drop_view(&d, &container, vname));
    run(&mut s, &vfolder, &ddl::create_view(&d, &container, vname, &format!("SELECT {} FROM {}", q("nome 'n'"), qn(parent))));
    let mut vpath = vfolder.clone();
    vpath.push(Seg::new(NodeKind::View, vname));
    let vtext = s.view_sql(&vpath).expect("view text");
    assert!(vtext.to_lowercase().contains("select"), "{vtext}");
    run(&mut s, &vpath, &ddl::drop_view(&d, &container, vname));
    // the cascade still works after the changes
    s.execute(&format!("DELETE FROM {} WHERE {} = 'Anna'", qn(parent), q("nome 'n'")), 1).unwrap();
    assert_eq!(count(&mut s, &format!("SELECT COUNT(*) FROM {}", qn(renamed))), "1");
    for n in [copy, renamed, parent] {
        run(&mut s, &at(n), &ddl::drop_table(&d, &holder(n)));
    }
    // a failing change inside a transaction leaves nothing behind (PostgreSQL, SQL Server)
    if d.transactional_ddl() {
        let mut bad = holder("t ok");
        bad.columns = vec![ddl::ColumnDef { name: "a".into(), data_type: int.into(), ..Default::default() }];
        let mut plan = ddl::create_table_plan(&d, &bad);
        plan.stmts.push("SELECT * FROM tabella_che_non_esiste".into());
        let e = s.run_ddl(&folder, &plan).unwrap_err();
        assert!(e.rolled_back, "{e:?}");
        assert!(s.table_def(&at("t ok")).map(|t| t.columns.is_empty()).unwrap_or(true), "rolled back");
    }
}

fn pg_schema_and_database(port: u16) {
    let c = cfg(DriverKind::Postgres, port, "postgres", "pass", "postgres");
    let mut s = open(&c).unwrap();
    let d = s.dialect();
    let dbs = vec![Seg::new(NodeKind::Folder, "databases"), Seg::new(NodeKind::Database, "postgres")];
    let sch = "schema 'x' \"y\"";
    let _ = s.execute(&format!("DROP SCHEMA {} CASCADE", quote_ident(DriverKind::Postgres, sch)), 1);
    s.run_ddl(&dbs, &ddl::create_schema(&d, sch)).unwrap();
    let mut base = dbs.clone();
    base.push(Seg::new(NodeKind::Schema, sch));
    sql_structure(c.clone(), base);
    s.run_ddl(&dbs, &ddl::drop_schema(&d, sch)).unwrap();
    // DROP DATABASE as an administration command
    let _ = s.admin("CREATE DATABASE \"dbnova drop\"");
    let plan = ddl::drop_database(&d, "dbnova drop");
    assert!(plan.admin);
    s.admin(&plan.stmts.join(";\n")).expect("drop database");
}

it!(structure_pg_17, pg_schema_and_database(35417));
it!(structure_pg_9_6, pg_schema_and_database(35496));
it!(structure_mariadb_10_3, {
    let mut c = cfg(DriverKind::MySql, 33103, "root", "pass", "");
    open(&c).unwrap().execute("CREATE DATABASE IF NOT EXISTS dbnova_it", 1).unwrap();
    c.database = "dbnova_it".into();
    sql_structure(c, under("dbnova_it", None))
});
it!(structure_mysql_8_4, {
    let mut c = cfg(DriverKind::MySql, 33084, "root", "pass", "");
    open(&c).unwrap().execute("CREATE DATABASE IF NOT EXISTS dbnova_it", 1).unwrap();
    c.database = "dbnova_it".into();
    sql_structure(c, under("dbnova_it", None))
});
it!(structure_sqlserver_2022, {
    let mut c = cfg(DriverKind::SqlServer, 31422, "sa", "Passw0rd!x", "master");
    c.trust_server_cert = true;
    sql_structure(c, under("master", Some("dbo")))
});

/// Collections and indexes through the same commands the preview shows.
fn mongo_structure(c: ConnectionConfig) {
    let mut s = open(&c).unwrap();
    let db = "dbnova_struct";
    let _ = s.run_ddl(&[], &ddl::mongo_drop_database(db));
    let run = |s: &mut Box<dyn Session>, plan: &ddl::DdlPlan| {
        assert!(plan.errors.is_empty(), "{:?}", plan.errors);
        s.run_ddl(&[], plan).unwrap_or_else(|e| panic!("{e:?}\n{}", plan.stmts.join("\n")))
    };
    let coll = "prodotti \"x\" 'y'";
    run(&mut s, &ddl::mongo_create_collection(db, coll));
    s.execute(
        &format!(
            "use {db}\ndb.getCollection({}).insertMany([{{categoria: 'a', prezzo: 1, sku: 1, creato: ISODate('2024-01-01T00:00:00Z')}}, {{categoria: 'b', prezzo: 2, sku: 2}}, {{categoria: 'a', prezzo: 3, sku: 3}}])",
            ddl::js(coll)
        ),
        10,
    )
    .unwrap();
    let ix = |name: &str, fields: Vec<(&str, i32)>| ddl::MongoIndex { name: name.into(), fields: fields.into_iter().map(|(f, o)| (f.to_string(), o)).collect(), ..Default::default() };
    run(&mut s, &ddl::mongo_create_index(db, coll, &ddl::MongoIndex { sparse: true, ..ix("per categoria", vec![("categoria", 1), ("prezzo", -1)]) }));
    run(&mut s, &ddl::mongo_create_index(db, coll, &ddl::MongoIndex { ttl_secs: Some(3600), ..ix("scade", vec![("creato", 1)]) }));
    run(&mut s, &ddl::mongo_create_index(db, coll, &ddl::MongoIndex { unique: true, ..ix("", vec![("sku", 1)]) }));
    let idx_path = [Seg::new(NodeKind::Database, db), Seg::new(NodeKind::Collection, coll), Seg::new(NodeKind::Folder, "indexes")];
    let names: Vec<String> = s.children(&idx_path).unwrap().into_iter().map(|n| n.seg.name).collect();
    assert!(names.contains(&"per categoria".to_string()) && names.contains(&"scade".to_string()) && names.contains(&"sku_1".to_string()), "{names:?}");
    let all = s.execute(&format!("use {db}\ndb.getCollection({}).getIndexes()", ddl::js(coll)), 20).unwrap().pop().unwrap();
    let text = format!("{:?} {:?}", all.documents, all.rows);
    assert!(text.contains("expireAfterSeconds") && text.contains("sparse") && text.contains("unique"), "{text}");
    // a repeated sku is refused by the unique index
    assert!(s.execute(&format!("use {db}\ndb.getCollection({}).insertOne({{sku: 1}})", ddl::js(coll)), 1).is_err());
    run(&mut s, &ddl::mongo_drop_index(db, coll, "per categoria"));
    assert!(!s.children(&idx_path).unwrap().iter().any(|n| n.seg.name == "per categoria"));
    assert!(!ddl::mongo_drop_index(db, coll, "_id_").errors.is_empty());
    assert!(s.execute(&format!("use {db}\ndb.getCollection({}).dropIndex('_id_')", ddl::js(coll)), 1).is_err());
    let renamed = "rinominata";
    run(&mut s, &ddl::mongo_rename_collection(db, coll, renamed));
    run(&mut s, &ddl::mongo_duplicate_collection(db, renamed, "copia", true));
    let n = |s: &mut Box<dyn Session>, c: &str| count(s, &format!("use {db}\ndb.getCollection({}).countDocuments({{}})", ddl::js(c)));
    assert_eq!(n(&mut s, "copia"), "3");
    run(&mut s, &ddl::mongo_empty_collection(db, "copia"));
    assert_eq!(n(&mut s, "copia"), "0");
    run(&mut s, &ddl::mongo_drop_collection(db, "copia"));
    run(&mut s, &ddl::mongo_drop_database(db));
    assert!(!s.children(&[]).unwrap().iter().any(|n| n.seg.name == db));
}
it!(structure_mongo_6, mongo_structure(cfg(DriverKind::MongoDb, 37060, "", "", "")));
it!(structure_mongo_4_0_auth, mongo_structure(cfg(DriverKind::MongoDb, 37040, "root", "pass", "")));
