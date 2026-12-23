//! A small sample SQLite database, created on first start.

use crate::model::{ConnectionConfig, DriverKind, app_dir};
use rusqlite::Connection;

/// In the data folder; screenshot and demo runs use a copy in the temporary folder instead, so
/// that what they do to it (queries, edits) never reaches the person's own.
pub fn sample_path() -> std::path::PathBuf {
    if crate::model::look_only() {
        let d = std::env::temp_dir().join("dbnova-demo");
        let _ = std::fs::create_dir_all(&d);
        return d.join("database-esempio.sqlite");
    }
    app_dir().join("database-esempio.sqlite")
}

pub fn ensure_sample() -> Result<std::path::PathBuf, String> {
    let path = sample_path();
    if path.exists() {
        return Ok(path);
    }
    let conn = Connection::open(&path).map_err(|e| e.to_string())?;
    conn.execute_batch(
        r#"
        CREATE TABLE artists (artist_id INTEGER PRIMARY KEY, name TEXT NOT NULL, country TEXT);
        CREATE TABLE albums (album_id INTEGER PRIMARY KEY, title TEXT NOT NULL, artist_id INTEGER REFERENCES artists(artist_id), year INTEGER);
        CREATE TABLE tracks (track_id INTEGER PRIMARY KEY, album_id INTEGER REFERENCES albums(album_id), name TEXT NOT NULL, genre TEXT, milliseconds INTEGER, unit_price REAL);
        CREATE TABLE customers (customer_id INTEGER PRIMARY KEY, first_name TEXT, last_name TEXT, city TEXT, country TEXT, email TEXT);
        CREATE TABLE invoices (invoice_id INTEGER PRIMARY KEY, customer_id INTEGER REFERENCES customers(customer_id), invoice_date TEXT, total REAL);
        CREATE INDEX idx_albums_artist ON albums(artist_id);
        CREATE INDEX idx_tracks_album ON tracks(album_id);
        CREATE INDEX idx_invoices_customer ON invoices(customer_id);
        CREATE VIEW album_summary AS
            SELECT a.title AS album, ar.name AS artist, COUNT(t.track_id) AS tracks, ROUND(SUM(t.milliseconds)/60000.0,1) AS minutes
            FROM albums a JOIN artists ar ON ar.artist_id=a.artist_id LEFT JOIN tracks t ON t.album_id=a.album_id
            GROUP BY a.album_id;
        CREATE VIEW top_customers AS
            SELECT c.first_name || ' ' || c.last_name AS customer, c.country, ROUND(SUM(i.total),2) AS spent
            FROM customers c JOIN invoices i ON i.customer_id=c.customer_id GROUP BY c.customer_id ORDER BY spent DESC;
        CREATE TRIGGER trg_invoice_total_check BEFORE INSERT ON invoices
            WHEN NEW.total < 0 BEGIN SELECT RAISE(ABORT, 'total must be positive'); END;
        "#,
    )
    .map_err(|e| e.to_string())?;

    let artists = [
        ("Northern Lights", "Norvegia"), ("Blue Harbour", "Italia"), ("Copper Sky", "USA"), ("Velvet Static", "UK"), // i18n:ok, data
        ("Lunar Choir", "Germania"), ("Saffron Road", "India"), ("Paper Tigers", "Canada"), ("Quiet Engines", "Svezia"),
    ];
    let genres = ["Rock", "Jazz", "Elettronica", "Pop", "Classica", "Folk"];
    let words = ["Night", "River", "Echo", "Signal", "Garden", "Mirror", "Glass", "Winter", "Neon", "Harbor", "Silver", "Ember"];
    let first = ["Giulia", "Marco", "Sofia", "Luca", "Emma", "Paolo", "Anna", "Davide", "Sara", "Pietro", "Chiara", "Matteo"];
    let last = ["Rossi", "Bianchi", "Martin", "Schmidt", "Dubois", "Novak", "Silva", "Kowalski", "Jensen", "Moreau"];
    let cities = [("Milano", "Italia"), ("Roma", "Italia"), ("Berlino", "Germania"), ("Parigi", "Francia"), ("Lisbona", "Portogallo"), ("Oslo", "Norvegia"), ("Toronto", "Canada")];

    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    for (i, (n, c)) in artists.iter().enumerate() {
        tx.execute("INSERT INTO artists VALUES (?1, ?2, ?3)", rusqlite::params![i as i64 + 1, n, c]).map_err(|e| e.to_string())?;
    }
    let mut seed: u64 = 7;
    let mut rnd = move |m: u64| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) % m
    };
    let mut track_id = 1;
    for album in 1..=20i64 {
        let artist = (album - 1) % artists.len() as i64 + 1;
        let title = format!("{} {}", words[rnd(words.len() as u64) as usize], words[rnd(words.len() as u64) as usize]);
        tx.execute("INSERT INTO albums VALUES (?1, ?2, ?3, ?4)", rusqlite::params![album, title, artist, 1975 + rnd(49) as i64])
            .map_err(|e| e.to_string())?;
        for _ in 0..(6 + rnd(7)) {
            let name = format!("{} of {}", words[rnd(words.len() as u64) as usize], words[rnd(words.len() as u64) as usize]);
            tx.execute(
                "INSERT INTO tracks VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                rusqlite::params![track_id, album, name, genres[rnd(genres.len() as u64) as usize], 150_000 + rnd(240_000) as i64, 0.99],
            )
            .map_err(|e| e.to_string())?;
            track_id += 1;
        }
    }
    for c in 1..=40i64 {
        let f = first[rnd(first.len() as u64) as usize];
        let l = last[rnd(last.len() as u64) as usize];
        let (city, country) = cities[rnd(cities.len() as u64) as usize];
        let email = format!("{}.{}{}@example.com", f.to_lowercase(), l.to_lowercase(), c);
        tx.execute("INSERT INTO customers VALUES (?1, ?2, ?3, ?4, ?5, ?6)", rusqlite::params![c, f, l, city, country, email])
            .map_err(|e| e.to_string())?;
    }
    for inv in 1..=150i64 {
        let date = format!("2025-{:02}-{:02}", 1 + rnd(12), 1 + rnd(28));
        let total = (1 + rnd(25)) as f64 * 0.99;
        tx.execute(
            "INSERT INTO invoices VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![inv, 1 + rnd(40) as i64, date, (total * 100.0).round() / 100.0],
        )
        .map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(path)
}

/// The connection to it, named in the language on screen (then the name is the user's: it doesn't
/// change with the language). The file's name is always the same.
pub fn sample_connection(id: u64) -> Option<ConnectionConfig> {
    let path = ensure_sample().ok()?;
    Some(ConnectionConfig {
        id,
        name: t!("Database di esempio (SQLite)").into(),
        driver_id: "sqlite".into(),
        kind: DriverKind::Sqlite,
        file_path: path.to_string_lossy().to_string(),
        sample: true,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Lang, with_lang};

    #[test]
    fn the_name_follows_the_language_and_the_file_does_not() {
        // the copy in the temporary folder, never the person's own
        crate::model::TEST_LOOK_ONLY.with(|t| t.set(true));
        let [it, en] = [Lang::It, Lang::En].map(|l| with_lang(l, || sample_connection(1)).unwrap());
        crate::model::TEST_LOOK_ONLY.with(|t| t.set(false));
        assert_eq!((it.name.as_str(), en.name.as_str()), ("Database di esempio (SQLite)", "Sample database (SQLite)"));
        assert_eq!(it.file_path, en.file_path);
        assert!(it.file_path.ends_with("database-esempio.sqlite") && it.sample && en.sample);
    }
}
