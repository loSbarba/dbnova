//! The open tabs, kept in `session.json` in the app's data folder so they come back at the next
//! start (also after a crash: the file is written a few seconds after each change).
//! Only what the person wrote is kept: never passwords, never query results. The file is
//! written to a temporary name and then renamed, so a crash mid-write can't leave half a file,
//! and only the user can read it (0600 on macOS/Linux: scripts can hold sensitive data).

use crate::db::Seg;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const VERSION: u32 = 1;

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct SavedTab {
    pub title: String,
    /// the connection's id (it may have been deleted since: then the tab has none)
    pub conn: Option<u64>,
    /// a table / collection tab: where it is in the navigator; None for a script
    pub data_path: Option<Vec<Seg>>,
    /// the script's text
    pub text: String,
    /// cursor position in the script (characters)
    pub cursor: usize,
    /// the file the script was opened from or saved to
    pub file: Option<PathBuf>,
    /// changed since it was last saved to its file
    pub dirty: bool,
    /// a table tab's filter
    pub filter: String,
    /// a table tab's view ("tabella", "elenco", "json"); empty in files before 0.7.1
    pub view: String,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Saved {
    pub version: u32,
    pub tabs: Vec<SavedTab>,
    /// index of the tab in front
    pub active: usize,
}

pub fn path() -> PathBuf {
    crate::model::app_dir().join("session.json")
}

/// The saved tabs, or None when there are none. A damaged file is ignored (with a line in
/// the log): the next save replaces it.
pub fn load_from(file: &Path) -> Option<Saved> {
    let text = std::fs::read_to_string(file).ok()?;
    match serde_json::from_str::<Saved>(&text) {
        Ok(s) if s.version <= VERSION => Some(s),
        Ok(s) => {
            crate::applog::write(&format!("Sessione: file delle schede di una versione più nuova ({}), ignorato", s.version));
            None
        }
        Err(e) => {
            crate::applog::write(&format!("Sessione: file delle schede illeggibile, ignorato ({e})"));
            None
        }
    }
}

pub fn load() -> Option<Saved> {
    load_from(&path())
}

/// Writes the tabs: first to a temporary file, then renamed over the old one (readable only by
/// the user).
pub fn save_to(file: &Path, s: &Saved) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(s).map_err(std::io::Error::other)?;
    crate::secrets::write_private(file, text.as_bytes())
}

pub fn save(s: &Saved) -> std::io::Result<()> {
    save_to(&path(), s)
}

/// Removes the saved tabs (option turned off, or "Chiudi tutte le schede"); not in screenshot
/// and demo runs (`model::look_only`).
pub fn clear() {
    if crate::model::look_only() {
        return;
    }
    let _ = std::fs::remove_file(path());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::NodeKind;

    fn dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("dbnova-session-test-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn tabs_come_back_as_they_were() {
        let f = dir().join("session.json");
        let s = Saved {
            version: VERSION,
            active: 1,
            tabs: vec![
                SavedTab { title: "<Vendite> Script-1".into(), conn: Some(4), text: "SELECT 1;\n-- è così".into(), cursor: 9, dirty: true, ..Default::default() },
                SavedTab {
                    title: "albums".into(),
                    conn: Some(4),
                    data_path: Some(vec![Seg::new(NodeKind::Folder, "tables"), Seg::new(NodeKind::Table, "albums")]),
                    filter: "year > 2000".into(),
                    view: "elenco".into(),
                    ..Default::default()
                },
            ],
        };
        save_to(&f, &s).unwrap();
        assert!(!f.with_file_name("session.json.tmp").exists(), "the temporary file is renamed");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600, "only the user reads it");
        }
        assert_eq!(load_from(&f), Some(s.clone()));
        // saving again replaces the file
        let mut s2 = s.clone();
        s2.tabs.truncate(1);
        save_to(&f, &s2).unwrap();
        assert_eq!(load_from(&f).unwrap().tabs.len(), 1);
    }

    /// A file written before 0.7.1 (no "view") is still read: the tab gets the default view.
    #[test]
    fn files_without_the_view_are_read() {
        let f = dir().join("vecchio.json");
        std::fs::write(&f, r#"{"version": 1, "active": 0, "tabs": [{"title": "albums", "conn": 4, "data_path": [{"kind": "Folder", "name": "tables"}, {"kind": "Table", "name": "albums"}], "text": "", "cursor": 0, "dirty": false, "filter": ""}]}"#).unwrap();
        let s = load_from(&f).expect("old file");
        assert_eq!(s.tabs[0].view, "");
        assert_eq!(s.tabs[0].title, "albums");
    }

    #[test]
    fn a_damaged_file_is_ignored() {
        let f = dir().join("rovinato.json");
        for bad in ["", "{", "[1,2]", "\u{0}\u{1}", r#"{"version": 1, "tabs": "x"}"#] {
            std::fs::write(&f, bad).unwrap();
            assert_eq!(load_from(&f), None, "{bad:?}");
        }
        std::fs::write(&f, r#"{"version": 99, "tabs": []}"#).unwrap();
        assert_eq!(load_from(&f), None, "a newer version's file is left alone");
        assert_eq!(load_from(&dir().join("non-esiste.json")), None);
    }
}
