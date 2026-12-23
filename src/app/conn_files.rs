use super::*;

impl App {
    /// File > Importa connessioni: picks a .dbnova file and opens it (asking its password if it has one).
    pub(super) fn start_conn_import(&mut self, ctx: &egui::Context) {
        let Some(path) = rfd::FileDialog::new().set_title(t!("Importa connessioni")).add_filter(t!("Connessioni Dbnova"), &["dbnova", "json"]).pick_file() else { return };
        self.import_conn_path(ctx, path);
    }

    /// Opens a .dbnova file for import (File > Importa connessioni, or a file given at start).
    pub(super) fn import_conn_path(&mut self, ctx: &egui::Context, path: PathBuf) {
        let name = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
        let fail = |app: &mut Self, msg: String| {
            app.toast(ctx, t!("Il file non si può importare"), false);
            app.value_view = Some((t!("Importa connessioni").into(), msg));
        };
        match std::fs::metadata(&path) {
            Ok(m) if m.len() > crate::transfer::MAX_BYTES => return fail(self, t!("Il file è troppo grande per essere un elenco di connessioni.").into()),
            Err(e) => return fail(self, format!("{}: {e}", path.display())),
            _ => {}
        }
        let text = match std::fs::read(&path) {
            Ok(bytes) => match String::from_utf8(bytes) {
                Ok(t) => t,
                Err(_) => return fail(self, t!("Questo file non è un elenco di connessioni di Dbnova (oppure è rovinato).").into()),
            },
            Err(e) => return fail(self, format!("{}: {e}", path.display())),
        };
        self.open_conn_bundle(ctx, name, text, None);
    }

    /// "Importa da DBeaver…": reads the files found (or picked) and opens the list.
    pub(super) fn open_dbeaver_files(&mut self, files: Vec<(String, PathBuf)>, searched: Vec<PathBuf>) {
        let mut dlg = DbvImport { files: Vec::new(), errors: Vec::new(), searched };
        for (project, path) in files {
            let text = match std::fs::metadata(&path) {
                Ok(m) if m.len() > crate::transfer::MAX_BYTES => Err(t!("file troppo grande").to_string()),
                Ok(_) => std::fs::read_to_string(&path).map_err(|e| e.to_string()),
                Err(e) => Err(e.to_string()),
            };
            match text.and_then(|t| crate::dbeaver::parse(&t, &project)) {
                Ok(mut parsed) => {
                    crate::dbeaver::mark_duplicates(&self.store, &mut parsed.found);
                    dlg.files.push((path, parsed));
                }
                Err(e) => dlg.errors.push((path, e)),
            }
        }
        let n: usize = dlg.files.iter().map(|f| f.1.found.len()).sum();
        crate::applog::write(&format!("Importa da DBeaver: {} file letti, {n} connessioni trovate, {} file non letti", dlg.files.len(), dlg.errors.len()));
        self.dbv_import = Some(dlg);
    }

    /// "Scegli un file…" in the DBeaver window.
    pub(super) fn pick_dbeaver_file(&mut self) {
        let start = crate::dbeaver::workspaces().into_iter().next();
        let mut d = rfd::FileDialog::new().set_title(t!("Importa da DBeaver")).add_filter(t!("Connessioni DBeaver"), &["json"]);
        if let Some(s) = start {
            d = d.set_directory(s);
        }
        let Some(path) = d.pick_file() else { return };
        // the project is the folder above .dbeaver (or the file's folder)
        let parent = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
        let proj_dir = if parent.file_name().is_some_and(|n| n == ".dbeaver") { parent.parent().map(|p| p.to_path_buf()).unwrap_or(parent) } else { parent };
        let project = proj_dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "DBeaver".into());
        let searched = self.dbv_import.as_ref().map(|d| d.searched.clone()).unwrap_or_default();
        self.open_dbeaver_files(vec![(project, path)], searched);
    }

    /// Reads an import file's content; an encrypted one first asks its password.
    pub(super) fn open_conn_bundle(&mut self, ctx: &egui::Context, name: String, text: String, password: Option<String>) {
        match crate::transfer::read(&text, password.as_deref()) {
            Ok(b) => {
                let rows = crate::transfer::plan(&self.store, &b);
                self.conn_import_pw = None;
                self.conn_import_snippets = true;
                self.conn_import = Some((name, b, rows));
            }
            Err(crate::transfer::ReadError::NeedsPassword) => self.conn_import_pw = Some((name, text, String::new(), None)),
            Err(crate::transfer::ReadError::WrongPassword) => self.conn_import_pw = Some((name, text, String::new(), Some(crate::transfer::ReadError::WrongPassword.to_string()))),
            Err(e) => {
                self.conn_import_pw = None;
                self.toast(ctx, t!("Il file non si può importare"), false);
                self.value_view = Some((t!("Importa connessioni").into(), e.to_string()));
            }
        }
    }

    /// File > Esporta connessioni: the chosen connections and the folders that hold them;
    /// passwords only when asked, and then the whole file is encrypted with `password`.
    pub(super) fn write_conn_export(&mut self, ctx: &egui::Context, ids: &[u64], password: Option<String>, snippets: &[crate::snippets::Snippet]) -> Result<bool, String> {
        if ids.is_empty() && snippets.is_empty() {
            return Err(t!("Scegli almeno una connessione").into());
        }
        if password.is_some() {
            for &id in ids {
                if !self.fill_password(id) {
                    self.unlock = Some((None, String::new(), None));
                    return Err(t!("Prima sblocca le password con la password principale, poi riprova.").into());
                }
            }
        }
        // one connection: the file takes its name
        let file_name = match ids {
            [one] => {
                let n = self.conn(*one).map(|c| c.name.clone()).unwrap_or_default();
                let safe: String = n.chars().map(|c| if c.is_alphanumeric() || "-_ ".contains(c) { c } else { '_' }).collect();
                format!("{}.dbnova", if safe.trim().is_empty() { t!("connessione") } else { safe.trim() })
            }
            [] => t!("snippet.dbnova").to_string(),
            _ => t!("connessioni.dbnova").to_string(),
        };
        let Some(path) = rfd::FileDialog::new().set_title(t!("Esporta connessioni")).add_filter(t!("Connessioni Dbnova"), &["dbnova"]).set_file_name(file_name).save_file() else {
            return Ok(false);
        };
        let conns: Vec<ConnectionConfig> = self.store.connections.iter().filter(|c| ids.contains(&c.id)).cloned().collect();
        let folders = self.store.folders_for(ids);
        let text = crate::transfer::export(&folders, &conns, snippets, password.as_deref(), crate::crypt::PBKDF2_ROUNDS)?;
        std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        let n = conns.len();
        let s = snippets.len();
        let done = |l: crate::i18n::Lang| match (s, password.is_some()) {
            (0, true) => tf_in!(l, "Connessioni esportate: {n} (con le password, file protetto)", n = n),
            (0, false) => tf_in!(l, "Connessioni esportate: {n} (senza password)", n = n),
            (_, true) => tf_in!(l, "Connessioni esportate: {n}, snippet: {snippet} (con le password, file protetto)", n = n, snippet = s),
            (_, false) => tf_in!(l, "Connessioni esportate: {n}, snippet: {snippet} (senza password)", n = n, snippet = s),
        };
        crate::applog::write(&done(crate::i18n::Lang::It));
        self.toast(ctx, done(crate::i18n::lang()), true);
        Ok(true)
    }
}
