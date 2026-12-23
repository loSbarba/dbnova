//! "Connetti ad un database": step 1 picks the database, step 2 holds the settings
//! (tabs Principale / Avanzate / Proprietà driver).

use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::model::{CATEGORIES, category_label, ConnectionConfig, DriverKind, SshAuth, drivers};
use crate::theme::{Palette, semibold};
use egui::{Align, Color32, CornerRadius, Layout, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, vec2};

pub struct Wizard {
    pub step: u8,
    pub editing: bool,
    pub cfg: ConnectionConfig,
    pub search: String,
    pub category: usize,
    pub sort_score: bool,
    pub tab: u8,
    pub test: Option<(bool, String)>,
    pub testing: bool,
    pub chosen: Option<&'static str>,
    pub notice: Option<String>,
    pub show_password: bool,
    /// test aid: open the database list already scrolled this far (pixels), once
    pub demo_scroll: Option<f32>,
    /// a new connection goes in this folder of the tree
    pub folder: Option<u64>,
    /// a test result just arrived: scroll its box into view once
    pub test_new: bool,
    /// "Dimentica chiave" of the SSH server was pressed: asks before removing the fingerprint
    pub confirm_forget_key: bool,
    /// the person chose the encrypted connection (SSL) themselves: no automatic default any more
    pub ssl_touched: bool,
    /// what the last change of "Connetti tramite" (Host / URL) has to say
    pub mode_note: ModeNote,
}

/// Shown under the address after "Connetti tramite" changed (or didn't).
#[derive(Default)]
pub enum ModeNote {
    #[default]
    None,
    /// URL → Host done; these settings of the "Avanzate" tab came from the address
    Moved(Vec<crate::connurl::Moved>),
    /// URL → Host refused: the parts of the address the fields can't hold
    StaysUrl(Vec<String>),
    /// Host → URL refused: what of the fields the address can't hold
    StaysHost(Vec<String>),
}

pub enum WizardAction {
    None,
    Cancel,
    Finish,
    Test,
}

impl Wizard {
    pub fn new() -> Self {
        Self {
            step: 1,
            editing: false,
            cfg: ConnectionConfig::default(),
            search: String::new(),
            category: 0,
            sort_score: true,
            tab: 0,
            test: None,
            testing: false,
            chosen: Some("sqlite"),
            notice: None,
            show_password: false,
            demo_scroll: None,
            folder: None,
            test_new: false,
            confirm_forget_key: false,
            ssl_touched: false,
            mode_note: ModeNote::None,
        }
    }

    /// "Connetti tramite": towards URL the address field shows the address made from the fields
    /// (without the password, which stays in its field); towards Host the fields are filled from
    /// the address. What can't be carried over leaves the mode as it is, with a note saying why.
    pub fn set_use_url(&mut self, url: bool) {
        self.mode_note = ModeNote::None;
        if url == self.cfg.use_url {
            return;
        }
        if url {
            let blockers = crate::connurl::host_only(&self.cfg);
            if !blockers.is_empty() {
                self.mode_note = ModeNote::StaysHost(blockers);
                return;
            }
            self.cfg.url = crate::connurl::to_url(&self.cfg);
            self.cfg.use_url = true;
        } else if self.cfg.url.trim().is_empty() {
            self.cfg.use_url = false;
        } else {
            match crate::connurl::from_url(&self.cfg) {
                Ok(p) => {
                    self.cfg = p.cfg;
                    if p.moved.contains(&crate::connurl::Moved::Ssl) {
                        self.ssl_touched = true;
                    }
                    if !p.moved.is_empty() {
                        self.mode_note = ModeNote::Moved(p.moved);
                    }
                }
                Err(parts) => self.mode_note = ModeNote::StaysUrl(parts),
            }
        }
    }

    /// A new PostgreSQL / MySQL connection towards another computer: encrypted connection
    /// "Obbligatoria" (with the certificate checked) unless the person chose otherwise; towards
    /// this computer, or through the SSH tunnel, the driver's default ("Se disponibile").
    /// Connections being edited keep what they have.
    pub fn auto_ssl(&mut self) {
        if self.editing || self.ssl_touched || !matches!(self.cfg.kind, DriverKind::Postgres | DriverKind::MySql) {
            return;
        }
        let host = if self.cfg.use_url { crate::db::tls::endpoint(&self.cfg).map(|(h, _)| h).unwrap_or_default() } else { self.cfg.host.clone() };
        let remote = !self.cfg.uses_tunnel() && !host.trim().is_empty() && !crate::db::net::is_loopback_host(&host);
        let want = if remote { "require".to_string() } else { ConnectionConfig::for_driver(self.cfg.driver()).ssl_mode };
        if self.cfg.ssl_mode != want {
            self.cfg.ssl_mode = want;
        }
    }

    pub fn edit(cfg: ConnectionConfig) -> Self {
        let mut w = Self::new();
        w.chosen = drivers().iter().find(|d| d.id == cfg.driver_id).map(|d| d.id);
        w.cfg = cfg;
        w.editing = true;
        w.step = 2;
        w
    }

    fn choose(&mut self, id: &'static str) {
        let d = crate::model::driver(id);
        if d.kind.is_none() {
            self.notice = Some(tf!("{nome} non è ancora disponibile in questa versione.", nome = d.title()));
            return;
        }
        let keep_name = self.cfg.name.clone();
        self.cfg = ConnectionConfig::for_driver(d);
        self.cfg.name = keep_name;
        self.step = 2;
        self.tab = 0;
        self.test = None;
        self.notice = None;
    }
}

fn section(ui: &mut Ui, p: &Palette, title: &str, add: impl FnOnce(&mut Ui)) {
    ui.add_space(6.0);
    ui.label(RichText::new(title).font(semibold(14.0)).color(p.text));
    ui.add_space(4.0);
    egui::Frame::new()
        .fill(p.surface2)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(12)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        });
}

/// "Certificato server": verified (with an optional CA file), one trusted certificate, or any
/// (with a warning that stays visible).
fn cert_options(ui: &mut Ui, p: &Palette, w: &mut Wizard) {
    ui.horizontal(|ui| {
        field_label(ui, p, t!("Certificato server:"));
        let r = ui.checkbox(&mut w.cfg.trust_server_cert, t!("Accetta qualsiasi certificato (non sicuro)"));
        if r.changed() && w.cfg.trust_server_cert {
            w.cfg.cert_sha256 = None;
        }
    });
    if w.cfg.trust_server_cert {
        ui.horizontal(|ui| {
            field_label(ui, p, "");
            ui.label(RichText::new("⚠").color(p.folder));
            ui.add(
                egui::Label::new(
                    RichText::new(t!("Il certificato e il nome del server non vengono verificati: chi intercetta la rete può fingersi il server e leggere password e dati."))
                        .small()
                        .color(p.err),
                )
                .wrap(),
            );
        });
        return;
    }
    if let Some(fp) = w.cfg.cert_sha256.clone() {
        ui.horizontal(|ui| {
            field_label(ui, p, t!("Certificato fidato:"));
            ui.add(egui::Label::new(RichText::new(&fp).monospace().size(11.0).color(p.text)).truncate()).on_hover_text(tf!("Impronta SHA-256: {impronta}", impronta = fp));
            if ui.small_button(t!("Dimentica")).on_hover_text(t!("Torna alla verifica normale del certificato")).clicked() {
                w.cfg.cert_sha256 = None;
            }
        });
    }
    ui.horizontal(|ui| {
        field_label(ui, p, t!("File CA (PEM):"));
        ui.add(egui::TextEdit::singleline(&mut w.cfg.ca_file).hint_text(t!("(solo le autorità del sistema)")).desired_width(ui.available_width() - 120.0));
        if ui.button(t!("Sfoglia…")).clicked() {
            if let Some(f) = rfd::FileDialog::new().add_filter(t!("Certificati"), &["pem", "crt", "cer"]).pick_file() {
                w.cfg.ca_file = f.to_string_lossy().to_string();
            }
        }
    });
}

/// A small square of an environment's colour (an empty frame for "Nessuno").
fn env_swatch(ui: &mut Ui, rgb: Option<[u8; 3]>) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
    match rgb {
        Some([r, g, b]) => {
            ui.painter().rect_filled(rect, CornerRadius::same(3), Color32::from_rgb(r, g, b));
        }
        None => {
            ui.painter().rect_stroke(rect, CornerRadius::same(3), Stroke::new(1.0, ui.visuals().weak_text_color()), StrokeKind::Inside);
        }
    };
}

fn field_label(ui: &mut Ui, p: &Palette, text: &str) {
    ui.add_sized([150.0, 24.0], egui::Label::new(RichText::new(text).color(p.weak)));
}

pub fn show(ctx: &egui::Context, w: &mut Wizard, p: &Palette) -> WizardAction {
    let mut action = WizardAction::None;
    w.auto_ssl();
    // as large as before (900 × 640) when the app window has room; smaller, the page shrinks
    // (and scrolls) so that header and buttons stay inside the app window
    let room = crate::theme::window_room(ctx);
    let body_h = (room.y - 154.0).clamp(200.0, 520.0);
    let modal = egui::Modal::new(egui::Id::new("connection-wizard")).show(ctx, |ui| {
        ui.set_width(room.x.min(900.0));
        ui.set_min_height(body_h + 120.0);
        // header
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(t!("Connetti ad un database")).small().color(p.weak));
                if w.step == 1 {
                    ui.label(RichText::new(t!("Seleziona il tuo database")).font(semibold(20.0)).color(p.text));
                    ui.label(RichText::new(t!("Crea una nuova connessione. Trova il database nell'elenco qui sotto.")).color(p.weak));
                } else {
                    let d = w.cfg.driver();
                    ui.label(RichText::new(d.label()).font(semibold(20.0)).color(p.text));
                    ui.label(RichText::new(d.detail()).color(p.weak));
                }
            });
            if w.step == 2 {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let d = w.cfg.driver();
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(52.0), Sense::hover());
                    crate::logos::db_icon(ui.painter(), rect, d, p, false);
                });
            }
        });
        ui.add_space(8.0);
        ui.separator();
        if w.step == 1 {
            step1(ui, w, p, body_h);
        } else {
            step2(ui, w, p, body_h);
        }
        ui.separator();
        // footer
        ui.horizontal(|ui| {
            if w.step == 2 {
                let label = if w.testing { t!("Connessione in corso…") } else { t!("Tenta di stabilire una connessione…") };
                if ui.add_enabled(!w.testing, egui::Button::new(label)).clicked() {
                    action = WizardAction::Test;
                }
                if w.testing {
                    ui.spinner();
                } else if let Some((ok, msg)) = &w.test {
                    // always visible, whatever tab or scroll position: the detail is in the box below
                    let (text, col) = if *ok { (t!("✔ Connessione riuscita"), p.ok) } else { (t!("✖ Connessione non riuscita"), p.err) };
                    ui.add(egui::Label::new(RichText::new(text).font(semibold(13.0)).color(col)).truncate()).on_hover_text(msg.as_str());
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(t!("Annulla")).clicked() {
                    action = WizardAction::Cancel;
                }
                let can_finish = w.step == 2;
                let fine = egui::Button::new(RichText::new(t!("Fine")).color(if can_finish { Color32::WHITE } else { p.weak }))
                    .fill(if can_finish { p.accent } else { p.surface2 })
                    .min_size(vec2(90.0, 28.0));
                if ui.add_enabled(can_finish, fine).clicked() {
                    action = WizardAction::Finish;
                }
                if ui.add_enabled(w.step == 1 && w.chosen.is_some(), egui::Button::new(t!("Avanti >"))).clicked() {
                    if let Some(id) = w.chosen {
                        w.choose(id);
                    }
                }
                if ui.add_enabled(w.step == 2 && !w.editing, egui::Button::new(t!("< Indietro"))).clicked() {
                    w.step = 1;
                }
            });
        });
    });
    if modal.should_close() && matches!(action, WizardAction::None) {
        action = WizardAction::Cancel;
    }
    action
}

fn step1(ui: &mut Ui, w: &mut Wizard, p: &Palette, h: f32) {
    // Fixed-size page: a separator inside an unbounded row would stretch forever.
    let width = ui.available_width();
    ui.allocate_ui_with_layout(vec2(width, h), Layout::left_to_right(Align::Min), |ui| {
        ui.set_min_size(vec2(width, h));
        ui.set_max_size(vec2(width, h));
        // categories
        ui.vertical(|ui| {
            ui.set_width(180.0);
            ui.set_height(h);
            ui.add_space(6.0);
            for (i, c) in CATEGORIES.iter().enumerate() {
                let sel = w.category == i;
                let (rect, resp) = ui.allocate_exact_size(vec2(176.0, 28.0), Sense::click());
                if sel {
                    ui.painter().rect_filled(rect, CornerRadius::same(7), p.accent_soft);
                } else if resp.hovered() {
                    ui.painter().rect_filled(rect, CornerRadius::same(7), p.hover);
                }
                icons::paint(ui.painter(), egui::Rect::from_center_size(rect.left_center() + vec2(16.0, 0.0), Vec2::splat(14.0)), Icon::Database, p);
                ui.painter().text(
                    rect.left_center() + vec2(32.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    category_label(c),
                    if sel { semibold(13.5) } else { egui::FontId::proportional(13.5) },
                    if sel { p.accent } else { p.text },
                );
                if resp.clicked() {
                    w.category = i;
                }
            }
        });
        let (line, _) = ui.allocate_exact_size(vec2(9.0, h), Sense::hover());
        ui.painter().line_segment([line.center_top(), line.center_bottom()], Stroke::new(1.0, p.border));
        ui.vertical(|ui| {
            ui.set_max_height(h);
            ui.horizontal(|ui| {
                icons::icon(ui, Icon::Search, p, 16.0);
                ui.add(egui::TextEdit::singleline(&mut w.search).hint_text(t!("Cerca un database…")).desired_width(360.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.radio_value(&mut w.sort_score, true, t!("Popolarità"));
                    ui.radio_value(&mut w.sort_score, false, t!("Nome"));
                    ui.label(RichText::new(t!("Ordina per:")).color(p.weak));
                });
            });
            if let Some(n) = &w.notice {
                ui.label(RichText::new(n).color(p.err));
            }
            ui.add_space(6.0);
            let cat = CATEGORIES[w.category];
            let q = w.search.to_lowercase();
            let mut list: Vec<_> = drivers()
                .iter()
                .filter(|d| cat == "All" || d.categories.contains(&cat))
                .filter(|d| q.is_empty() || d.title().to_lowercase().contains(&q) || d.detail().to_lowercase().contains(&q))
                .collect();
            if w.sort_score {
                list.sort_by(|a, b| b.score.cmp(&a.score).then(a.kind.is_none().cmp(&b.kind.is_none())));
            } else {
                list.sort_by(|a, b| a.title().cmp(b.title()));
            }
            let mut area = egui::ScrollArea::vertical().max_height(h - 50.0).auto_shrink(false);
            if let Some(y) = w.demo_scroll.take() {
                area = area.vertical_scroll_offset(y);
            }
            area.show(ui, |ui| {
                // every tile has the same height; logo, name (up to 2 lines) and the small line sit
                // at the same places in all of them
                let tile = vec2(128.0, 124.0);
                let per_row = ((ui.available_width() + 10.0) / (tile.x + 10.0)).floor().max(1.0) as usize;
                for chunk in list.chunks(per_row) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        for d in chunk {
                            let (rect, resp) = ui.allocate_exact_size(tile, Sense::click());
                            let sel = w.chosen == Some(d.id);
                            let avail = d.kind.is_some();
                            let fill = if sel { p.accent_soft } else if resp.hovered() { p.hover } else { p.surface };
                            ui.painter().rect_filled(rect, CornerRadius::same(12), fill);
                            ui.painter().rect_stroke(
                                rect,
                                CornerRadius::same(12),
                                Stroke::new(if sel { 1.5 } else { 1.0 }, if sel { p.accent } else { p.border }),
                                StrokeKind::Inside,
                            );
                            let b = egui::Rect::from_center_size(rect.center_top() + vec2(0.0, 38.0), Vec2::splat(46.0));
                            crate::logos::db_icon(ui.painter(), b, d, p, !avail);
                            // the name: up to two centred lines from a fixed top, then "…"
                            let name = crate::fit::fit(ui.painter(), d.title(), semibold(13.0), if avail { p.text } else { p.weak }, tile.x - 14.0, 2, true);
                            ui.painter().galley(rect.center_top() + vec2(0.0, 68.0), name.galley.clone(), p.text);
                            let (small, small_col) = if !avail {
                                (t!("in arrivo"), p.weak)
                            } else if d.id == "mongodb" {
                                ("2.6+", p.ok)
                            } else {
                                (d.tag(), p.weak)
                            };
                            if !small.is_empty() {
                                ui.painter().text(rect.center_bottom() - vec2(0.0, 11.0), egui::Align2::CENTER_CENTER, small, egui::FontId::proportional(10.5), small_col);
                            }
                            let tip = if name.cut { format!("{}\n{}", d.label(), d.detail()) } else { d.detail().to_string() };
                            let resp = resp.on_hover_text(tip);
                            if resp.clicked() {
                                w.chosen = Some(d.id);
                                w.notice = None;
                            }
                            if resp.double_clicked() {
                                w.choose(d.id);
                            }
                        }
                    });
                    ui.add_space(10.0);
                }
            });
        });
    });
}

/// The tabs of step 2: (number, name). "SSH" only for server connections.
const TAB_SSH: u8 = 2;
const TAB_DRIVER: u8 = 3;

/// "Tunnel SSH": the SSH server, how to log in, and the server key accepted so far.
fn ssh_tab(ui: &mut Ui, p: &Palette, w: &mut Wizard) {
    section(ui, p, t!("Tunnel SSH"), |ui| {
        ui.checkbox(&mut w.cfg.ssh.enabled, t!("Collegati attraverso un server SSH"));
        ui.add(
            egui::Label::new(
                RichText::new(
                    t!("Dbnova entra nel server SSH e da lì raggiunge il database: host e porta della scheda Principale sono quelli visti dal server SSH (spesso localhost)."),
                )
                .small()
                .color(p.weak),
            )
            .wrap(),
        );
        if !w.cfg.ssh.enabled {
            return;
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            field_label(ui, p, t!("Host SSH:"));
            let host = ui.add(egui::TextEdit::singleline(&mut w.cfg.ssh.host).hint_text("bastion.example.com").desired_width(260.0));
            ui.label(RichText::new(t!("Porta:")).color(p.weak));
            let port = ui.add(egui::DragValue::new(&mut w.cfg.ssh.port).range(1..=65535));
            // another server: the key accepted for the old one doesn't count any more
            if (host.changed() || port.changed()) && w.cfg.ssh.host_key.is_some() {
                w.cfg.ssh.host_key = None;
                w.cfg.ssh.host_key_type.clear();
            }
        });
        ui.horizontal(|ui| {
            field_label(ui, p, t!("Utente SSH:"));
            ui.add(egui::TextEdit::singleline(&mut w.cfg.ssh.user).desired_width(260.0));
        });
        ui.horizontal(|ui| {
            field_label(ui, p, t!("Autenticazione:"));
            ui.radio_value(&mut w.cfg.ssh.auth, SshAuth::Password, "Password");
            ui.radio_value(&mut w.cfg.ssh.auth, SshAuth::Key, t!("Chiave privata"));
            ui.radio_value(&mut w.cfg.ssh.auth, SshAuth::Agent, t!("Agente SSH"));
        });
        match w.cfg.ssh.auth {
            SshAuth::Password => {
                ui.horizontal(|ui| {
                    field_label(ui, p, t!("Password SSH:"));
                    ui.add(egui::TextEdit::singleline(&mut w.cfg.ssh.secret).password(!w.show_password).desired_width(260.0));
                    ui.checkbox(&mut w.show_password, t!("Mostra"));
                    ui.checkbox(&mut w.cfg.ssh.save_secret, t!("Salva password"));
                });
            }
            SshAuth::Key => {
                ui.horizontal(|ui| {
                    field_label(ui, p, t!("File della chiave:"));
                    ui.add(egui::TextEdit::singleline(&mut w.cfg.ssh.key_path).hint_text("~/.ssh/id_ed25519").desired_width(ui.available_width() - 120.0));
                    if ui.button(t!("Sfoglia…")).clicked() {
                        let mut d = rfd::FileDialog::new().set_title(t!("Chiave privata SSH"));
                        if let Some(dir) = dirs::home_dir().map(|h| h.join(".ssh")).filter(|d| d.is_dir()) {
                            d = d.set_directory(dir);
                        }
                        if let Some(f) = d.pick_file() {
                            w.cfg.ssh.key_path = f.to_string_lossy().to_string();
                        }
                    }
                });
                ui.horizontal(|ui| {
                    field_label(ui, p, "Passphrase:");
                    ui.add(egui::TextEdit::singleline(&mut w.cfg.ssh.secret).password(!w.show_password).hint_text(t!("(se la chiave è protetta)")).desired_width(260.0));
                    ui.checkbox(&mut w.show_password, t!("Mostra"));
                    ui.checkbox(&mut w.cfg.ssh.save_secret, t!("Salva passphrase"));
                });
                ui.horizontal(|ui| {
                    field_label(ui, p, "");
                    ui.label(RichText::new(t!("Formati OpenSSH e PEM. Della chiave si salva solo il percorso, mai il contenuto.")).small().color(p.weak));
                });
            }
            SshAuth::Agent => {
                let text = if cfg!(target_os = "windows") {
                    t!("Usa le chiavi dell'agente OpenSSH (servizio «OpenSSH Authentication Agent», chiavi aggiunte con ssh-add) oppure di Pageant.")
                } else {
                    t!("Usa le chiavi di ssh-agent (variabile SSH_AUTH_SOCK, chiavi aggiunte con ssh-add).")
                };
                ui.horizontal(|ui| {
                    field_label(ui, p, "");
                    ui.add(egui::Label::new(RichText::new(text).small().color(p.weak)).wrap());
                });
            }
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            field_label(ui, p, t!("Chiave del server:"));
            match w.cfg.ssh.host_key.clone() {
                Some(fp) => {
                    let ty = if w.cfg.ssh.host_key_type.is_empty() { String::new() } else { format!("{} ", w.cfg.ssh.host_key_type) };
                    ui.add(egui::Label::new(RichText::new(format!("{ty}{fp}")).monospace().size(11.0).color(p.text)).truncate())
                        .on_hover_text(t!("Impronta accettata: un server con un'altra chiave viene bloccato"));
                    if !w.confirm_forget_key && ui.small_button(t!("Dimentica chiave")).clicked() {
                        w.confirm_forget_key = true;
                    }
                }
                None => {
                    ui.add(
                        egui::Label::new(
                            RichText::new(t!("non ancora confermata: al primo collegamento Dbnova mostra l'impronta e chiede conferma (se non è già in known_hosts)"))
                                .small()
                                .color(p.weak),
                        )
                        .wrap(),
                    );
                }
            }
        });
        if w.confirm_forget_key {
            ui.horizontal(|ui| {
                field_label(ui, p, "");
                ui.label(RichText::new("⚠").color(p.folder));
                ui.add(
                    egui::Label::new(
                        RichText::new(t!("Dimenticare la chiave accettata? Al prossimo collegamento la chiave del server verrà mostrata di nuovo da confermare."))
                            .small()
                            .color(p.text),
                    )
                    .wrap(),
                );
            });
            ui.horizontal(|ui| {
                field_label(ui, p, "");
                if ui.button(RichText::new(t!("Sì, dimentica la chiave")).color(p.err)).clicked() {
                    w.cfg.ssh.host_key = None;
                    w.cfg.ssh.host_key_type.clear();
                    w.confirm_forget_key = false;
                }
                if ui.button(t!("Annulla")).clicked() {
                    w.confirm_forget_key = false;
                }
            });
        }
        if w.cfg.kind.is_mongo() {
            ui.add_space(4.0);
            ui.label(
                RichText::new(t!("MongoDB attraverso il tunnel: un solo server (niente mongodb+srv:// né replica set); il TLS, se attivo, lo fa il tunnel con il nome reale del server."))
                    .small()
                    .color(p.weak),
            );
        }
    });
}

/// Under the address: why "Connetti tramite" didn't change, or what went to the "Avanzate" tab.
fn mode_note(ui: &mut Ui, p: &Palette, note: &ModeNote) {
    let (title, parts, end, warn) = match note {
        ModeNote::None => return,
        ModeNote::Moved(what) => {
            let text = tf!("Dall'indirizzo: {parti} ora nella scheda Avanzate.", parti = what.iter().map(|m| m.label()).collect::<Vec<_>>().join(", "));
            (text, &[][..], "", false)
        }
        ModeNote::StaysUrl(parts) => (
            t!("Questo indirizzo non si può trasformare nei campi Host, perché contiene:").to_string(),
            &parts[..],
            t!("Si usa solo in modalità URL, quindi la connessione resta così. Per passare a Host, togli queste parti dall'indirizzo."),
            true,
        ),
        ModeNote::StaysHost(parts) => (
            t!("Questa connessione non si può scrivere come URL, perché:").to_string(),
            &parts[..],
            t!("Si usa solo in modalità Host, quindi la connessione resta così."),
            true,
        ),
    };
    ui.horizontal(|ui| {
        field_label(ui, p, "");
        if warn {
            ui.label(RichText::new("⚠").color(p.folder));
        }
        ui.vertical(|ui| {
            ui.add(egui::Label::new(RichText::new(title).small().color(p.text)).wrap());
            for part in parts {
                ui.add(egui::Label::new(RichText::new(format!("•  {part}")).small().color(p.text)).wrap());
            }
            if !end.is_empty() {
                ui.add(egui::Label::new(RichText::new(end).small().color(p.weak)).wrap());
            }
        });
    });
}

fn step2(ui: &mut Ui, w: &mut Wizard, p: &Palette, h: f32) {
    let kind = w.cfg.kind;
    let tabs: &[(u8, &str)] = if kind.is_file() {
        &[(0, tn!("Principale")), (1, tn!("Avanzate")), (TAB_DRIVER, tn!("Proprietà driver"))]
    } else {
        &[(0, tn!("Principale")), (1, tn!("Avanzate")), (TAB_SSH, "SSH"), (TAB_DRIVER, tn!("Proprietà driver"))]
    };
    ui.horizontal(|ui| {
        for (i, t) in tabs {
            let label = if *i == TAB_SSH && w.cfg.ssh.enabled { format!("{t} ●") } else { tr(t).to_string() };
            if ui.selectable_label(w.tab == *i, label).clicked() {
                w.tab = *i;
            }
        }
    });
    egui::ScrollArea::vertical().max_height(h - 40.0).min_scrolled_height(h - 40.0).auto_shrink(false).show(ui, |ui| match w.tab {
        0 => {
            section(ui, p, "Server", |ui| {
                if !kind.is_file() {
                    ui.horizontal(|ui| {
                        field_label(ui, p, t!("Connetti tramite:"));
                        let mut url = w.cfg.use_url;
                        ui.radio_value(&mut url, false, "Host");
                        ui.radio_value(&mut url, true, "URL");
                        if url != w.cfg.use_url {
                            w.set_use_url(url);
                        }
                    });
                }
                ui.horizontal(|ui| {
                    field_label(ui, p, "URL:");
                    if w.cfg.use_url {
                        let hint = match kind {
                            DriverKind::MongoDb => t!("mongodb://utente:password@host:27017/?authSource=admin"),
                            DriverKind::SqlServer => "server=tcp:host,1433;database=master;user=sa;password=…;TrustServerCertificate=true",
                            DriverKind::Postgres => t!("postgresql://utente:password@host:5432/database"),
                            _ => t!("mysql://utente:password@host:3306/database"),
                        };
                        if ui.add(egui::TextEdit::singleline(&mut w.cfg.url).hint_text(hint).desired_width(f32::INFINITY)).changed() {
                            w.mode_note = ModeNote::None;
                        }
                    } else {
                        let mut preview = w.cfg.url_preview();
                        ui.add_enabled(false, egui::TextEdit::singleline(&mut preview).desired_width(f32::INFINITY));
                    }
                });
                mode_note(ui, p, &w.mode_note);
                if kind == DriverKind::Csv {
                    ui.horizontal(|ui| {
                        field_label(ui, p, t!("Cartella o file CSV:"));
                        ui.add(egui::TextEdit::singleline(&mut w.cfg.file_path).desired_width(ui.available_width() - 210.0));
                        if ui.button(t!("Cartella…")).clicked() {
                            if let Some(f) = rfd::FileDialog::new().pick_folder() {
                                w.cfg.file_path = f.to_string_lossy().to_string();
                            }
                        }
                        if ui.button(t!("File…")).clicked() {
                            if let Some(f) = rfd::FileDialog::new().add_filter("CSV", &["csv", "tsv", "txt"]).pick_file() {
                                w.cfg.file_path = f.to_string_lossy().to_string();
                            }
                        }
                    });
                    ui.label(RichText::new(t!("Ogni file diventa una tabella da interrogare in SQL. I file non vengono modificati.")).small().color(p.weak));
                } else if kind.is_file() {
                    ui.horizontal(|ui| {
                        field_label(ui, p, t!("Percorso del file:"));
                        ui.add(egui::TextEdit::singleline(&mut w.cfg.file_path).desired_width(ui.available_width() - 190.0));
                        if ui.button(t!("Sfoglia…")).clicked() {
                            if let Some(f) = rfd::FileDialog::new()
                                .add_filter("SQLite", &["db", "sqlite", "sqlite3", "db3"])
                                .add_filter(t!("Tutti i file"), &["*"])
                                .pick_file()
                            {
                                w.cfg.file_path = f.to_string_lossy().to_string();
                            }
                        }
                        if ui.button(t!("Crea nuovo…")).clicked() {
                            if let Some(f) = rfd::FileDialog::new().add_filter("SQLite", &["sqlite", "db"]).set_file_name(t!("nuovo.sqlite")).save_file() {
                                w.cfg.file_path = f.to_string_lossy().to_string();
                            }
                        }
                    });
                } else if !w.cfg.use_url {
                    ui.horizontal(|ui| {
                        field_label(ui, p, "Server host:");
                        ui.add(egui::TextEdit::singleline(&mut w.cfg.host).desired_width(ui.available_width() - 150.0));
                        ui.label(RichText::new(t!("Porta:")).color(p.weak));
                        let mut port = w.cfg.port.to_string();
                        if ui.add(egui::TextEdit::singleline(&mut port).desired_width(70.0)).changed() {
                            w.cfg.port = port.trim().parse().unwrap_or(0);
                        }
                    });
                    ui.horizontal(|ui| {
                        field_label(ui, p, "Database:");
                        let hint = if kind.is_mongo() { t!("(facoltativo) database iniziale") } else { "" };
                        ui.add(egui::TextEdit::singleline(&mut w.cfg.database).hint_text(hint).desired_width(ui.available_width() - 190.0));
                        if kind != DriverKind::Postgres && kind != DriverKind::SqlServer {
                            ui.checkbox(&mut w.cfg.show_all_databases, t!("Mostra tutti i database"));
                        }
                    });
                }
            });
            if !kind.is_file() && !w.cfg.use_url {
                section(ui, p, t!("Autenticazione"), |ui| {
                    ui.horizontal(|ui| {
                        field_label(ui, p, t!("Nome utente:"));
                        ui.add(egui::TextEdit::singleline(&mut w.cfg.user).desired_width(260.0));
                    });
                    ui.horizontal(|ui| {
                        field_label(ui, p, "Password:");
                        ui.add(egui::TextEdit::singleline(&mut w.cfg.password).password(!w.show_password).desired_width(260.0));
                        ui.checkbox(&mut w.show_password, t!("Mostra"));
                        ui.checkbox(&mut w.cfg.save_password, t!("Salva password"));
                    });
                    if kind.is_mongo() {
                        ui.horizontal(|ui| {
                            field_label(ui, p, t!("Database di autenticazione:"));
                            ui.add(egui::TextEdit::singleline(&mut w.cfg.auth_db).desired_width(160.0));
                        });
                        ui.horizontal(|ui| {
                            field_label(ui, p, t!("Meccanismo:"));
                            // the saved value is the Italian word
                            let shown = |m: &str| {
                                let auto = m == "Automatico"; // i18n:ok
                                if auto { t!("Automatico").to_string() } else { m.to_string() }
                            };
                            egui::ComboBox::from_id_salt("mech").selected_text(shown(&w.cfg.auth_mechanism)).show_ui(ui, |ui| {
                                for m in ["Automatico", "SCRAM-SHA-256", "SCRAM-SHA-1", "MONGODB-CR"] { // i18n:ok
                                    ui.selectable_value(&mut w.cfg.auth_mechanism, m.to_string(), shown(m));
                                }
                            });
                            ui.label(RichText::new(t!("Automatico sceglie in base alla versione: SCRAM-SHA-256 (4.0+), SCRAM-SHA-1 (3.0+), MONGODB-CR (2.6)")).small().color(p.weak));
                        });
                    }
                });
            }
            section(ui, p, t!("Dettagli connessione"), |ui| {
                ui.horizontal(|ui| {
                    field_label(ui, p, t!("Nome connessione:"));
                    let hint = default_name(&w.cfg);
                    ui.add(egui::TextEdit::singleline(&mut w.cfg.name).hint_text(hint).desired_width(360.0));
                });
                ui.horizontal(|ui| {
                    field_label(ui, p, t!("Ambiente:"));
                    // "Personalizzato": no named environment, a colour and a short text of one's own
                    let personal = w.cfg.environment.is_empty() && w.cfg.color.is_some();
                    let current = if personal { t!("Personalizzato") } else { crate::model::ENVIRONMENTS.iter().find(|e| e.0 == w.cfg.environment).map(|e| tr(e.1)).unwrap_or(t!("Nessuno")) };
                    egui::ComboBox::from_id_salt("environment").selected_text(current).width(170.0).show_ui(ui, |ui| {
                        for (key, name) in crate::model::ENVIRONMENTS {
                            ui.horizontal(|ui| {
                                env_swatch(ui, crate::model::environment_rgb(key));
                                let on = !personal && w.cfg.environment == *key;
                                if ui.selectable_label(on, tr(name)).clicked() {
                                    w.cfg.environment = key.to_string();
                                    if key.is_empty() {
                                        w.cfg.color = None;
                                    }
                                }
                            });
                        }
                        ui.horizontal(|ui| {
                            env_swatch(ui, Some(w.cfg.color.unwrap_or([37, 99, 235])));
                            if ui.selectable_label(personal, t!("Personalizzato")).clicked() {
                                w.cfg.environment.clear();
                                w.cfg.color = Some(w.cfg.color.unwrap_or([37, 99, 235]));
                            }
                        });
                    });
                    if personal {
                        ui.label(RichText::new(t!("Etichetta:")).color(p.weak));
                        let r = ui.add(egui::TextEdit::singleline(&mut w.cfg.env_label).char_limit(crate::model::ENV_LABEL_MAX).hint_text("CUSTOM").desired_width(90.0));
                        r.on_hover_text(t!("Il testo dell'etichetta accanto al nome (al massimo 8 caratteri)"));
                        if let Some(c) = &mut w.cfg.color {
                            egui::color_picker::color_edit_button_srgb(ui, c);
                        }
                    } else if !w.cfg.environment.is_empty() {
                        let mut custom = w.cfg.color.is_some();
                        if ui.checkbox(&mut custom, t!("Colore personalizzato")).changed() {
                            w.cfg.color = if custom { Some(crate::model::environment_rgb(&w.cfg.environment).unwrap_or([37, 99, 235])) } else { None };
                        }
                        if let Some(c) = &mut w.cfg.color {
                            egui::color_picker::color_edit_button_srgb(ui, c);
                        }
                    }
                });
                // how it will look in the list of connections
                if let Some((text, [r, g, b])) = w.cfg.env_badge() {
                    ui.horizontal(|ui| {
                        field_label(ui, p, "");
                        let col = Color32::from_rgb(r, g, b);
                        let galley = crate::app::pill_galley(ui, &text);
                        let (rect, _) = ui.allocate_exact_size(vec2(galley.size().x + 12.0, 16.0), egui::Sense::hover());
                        crate::app::paint_pill(ui.painter(), rect, col, galley);
                        ui.label(RichText::new(t!("così appare accanto al nome della connessione")).small().color(p.weak));
                    });
                }
                if w.cfg.is_production() {
                    ui.horizontal(|ui| {
                        field_label(ui, p, "");
                        ui.label(RichText::new(t!("Su Produzione ogni istruzione che modifica i dati chiede conferma prima di partire.")).small().color(p.weak));
                    });
                }
                ui.horizontal(|ui| {
                    field_label(ui, p, t!("Sola lettura:"));
                    ui.checkbox(&mut w.cfg.read_only, t!("Impedisci le modifiche ai dati"))
                        .on_hover_text(t!("La sessione si apre in sola lettura dove il database lo permette, e le istruzioni che modificano dati o struttura vengono bloccate prima dell'invio"));
                });
            });
            if let Some((ok, msg)) = &w.test {
                ui.add_space(8.0);
                let shown = egui::Frame::new()
                    .fill(if *ok { p.ok.gamma_multiply(0.12) } else { p.err.gamma_multiply(0.12) })
                    .stroke(Stroke::new(1.0, if *ok { p.ok } else { p.err }))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(12)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(if *ok { t!("✔ Connessione riuscita") } else { t!("✖ Connessione non riuscita") }).font(semibold(14.0)).color(if *ok { p.ok } else { p.err }));
                        if crate::db::split_details(msg).1.is_some() {
                            crate::app::error_body(ui, p, msg, "wizard-test-err");
                        } else {
                            ui.add(egui::Label::new(RichText::new(msg).color(p.text)).selectable(true));
                        }
                    });
                // a new result scrolls into view once
                if w.test_new {
                    shown.response.scroll_to_me(Some(Align::Max));
                    w.test_new = false;
                }
            }
        }
        1 => {
            section(ui, p, t!("Avanzate"), |ui| {
                ui.horizontal(|ui| {
                    field_label(ui, p, t!("Timeout di connessione:"));
                    let mut secs = (w.cfg.connect_timeout_ms / 1000) as u32;
                    if ui.add(egui::DragValue::new(&mut secs).range(1..=120).suffix(" s")).changed() {
                        w.cfg.connect_timeout_ms = secs as u64 * 1000;
                    }
                    ui.label(RichText::new(t!("quanto aspettare il server quando ci si collega (le query hanno un limite a parte)")).small().color(p.weak));
                });
                ui.horizontal(|ui| {
                    field_label(ui, p, t!("Limite di tempo query:"));
                    let mut general = w.cfg.query_timeout_secs.is_none();
                    if ui.checkbox(&mut general, t!("Usa l'impostazione generale")).changed() {
                        w.cfg.query_timeout_secs = if general { None } else { Some(60) };
                    }
                    if let Some(s) = &mut w.cfg.query_timeout_secs {
                        ui.add(egui::DragValue::new(s).range(0..=86_400).suffix(" s"));
                        ui.label(RichText::new(t!("0 = nessun limite")).small().color(p.weak));
                    }
                });
                match kind {
                    DriverKind::MongoDb => {
                        ui.horizontal(|ui| {
                            field_label(ui, p, "Replica set:");
                            ui.add(egui::TextEdit::singleline(&mut w.cfg.replica_set).hint_text(t!("(nessuno)")).desired_width(200.0));
                        });
                        ui.horizontal(|ui| {
                            field_label(ui, p, t!("Connessione diretta:"));
                            ui.checkbox(&mut w.cfg.direct_connection, t!("Collegati solo a questo server (consigliato senza replica set)"));
                        });
                        ui.horizontal(|ui| {
                            field_label(ui, p, "TLS / SSL:");
                            ui.checkbox(&mut w.cfg.tls, t!("Usa TLS"));
                        });
                        cert_options(ui, p, w);
                        ui.add_space(6.0);
                        ui.label(RichText::new(t!("Versioni supportate: MongoDB 2.6, 3.x, 4.x, 5.x, 6.x, 7.x, 8.x e successive, anche DocumentDB, Cosmos DB e FerretDB.")).color(p.weak));
                    }
                    DriverKind::Postgres | DriverKind::MySql | DriverKind::SqlServer => {
                        ui.horizontal(|ui| {
                            field_label(ui, p, t!("Connessione cifrata (SSL):"));
                            egui::ComboBox::from_id_salt("sslmode")
                                .selected_text(match w.cfg.ssl_mode.as_str() {
                                    "require" => t!("Obbligatoria"),
                                    "disable" => t!("Disattivata"),
                                    _ => t!("Se disponibile"),
                                })
                                .show_ui(ui, |ui| {
                                    for (v, label) in [("prefer", t!("Se disponibile")), ("require", t!("Obbligatoria")), ("disable", t!("Disattivata"))] {
                                        if ui.selectable_value(&mut w.cfg.ssl_mode, v.to_string(), label).clicked() {
                                            w.ssl_touched = true;
                                        }
                                    }
                                });
                        });
                        if kind != DriverKind::SqlServer && w.cfg.ssl_mode == "prefer" && !w.cfg.uses_tunnel() {
                            ui.horizontal(|ui| {
                                field_label(ui, p, "");
                                ui.add(
                                    egui::Label::new(RichText::new(t!("Verso un altro computer, se la cifratura non è disponibile Dbnova chiede prima di continuare in chiaro.")).small().color(p.weak))
                                        .wrap(),
                                );
                            });
                        }
                        cert_options(ui, p, w);
                        if kind == DriverKind::MySql {
                            ui.horizontal(|ui| {
                                field_label(ui, p, t!("Chiave pubblica server:"));
                                ui.add(egui::TextEdit::singleline(&mut w.cfg.server_key_file).hint_text(t!("(facoltativa, file PEM)")).desired_width(ui.available_width() - 120.0))
                                    .on_hover_text(t!("Senza cifratura, la password viene cifrata con questa chiave invece che con quella mandata dal server"));
                                if ui.button(t!("Sfoglia…")).clicked() {
                                    if let Some(f) = rfd::FileDialog::new().add_filter(t!("Chiave pubblica"), &["pem", "pub", "key"]).pick_file() {
                                        w.cfg.server_key_file = f.to_string_lossy().to_string();
                                    }
                                }
                            });
                        }
                        let note = match kind {
                            DriverKind::Postgres => t!("Versioni: PostgreSQL 8.x e successive (testate 9.6 e 17), e servizi compatibili."),
                            DriverKind::MySql => t!("Versioni: MySQL 5.x, 8.x, 9.x e MariaDB 10+ (testate MySQL 5.7, 8.4 e MariaDB 10.3)."),
                            _ => t!("Versioni: SQL Server 2008 e successive e Azure SQL (testate 2017 e 2022)."),
                        };
                        ui.add_space(6.0);
                        ui.label(RichText::new(note).color(p.weak));
                    }
                    _ => {
                        ui.label(RichText::new(t!("Nessuna altra impostazione per questo database.")).color(p.weak));
                    }
                }
            });
        }
        TAB_SSH if !kind.is_file() => ssh_tab(ui, p, w),
        _ => {
            let d = w.cfg.driver();
            let lib = match kind {
                DriverKind::Sqlite => t!("SQLite integrato (rusqlite)"),
                DriverKind::Postgres => t!("client PostgreSQL nativo"),
                DriverKind::MySql => t!("client MySQL/MariaDB nativo"),
                DriverKind::SqlServer => t!("client TDS 7.3+ nativo"),
                DriverKind::MongoDb => t!("driver ufficiale (4.4+) e protocollo diretto per 2.6 – 4.2 e versioni più nuove"),
                DriverKind::Csv => t!("lettore CSV integrato + SQLite in memoria"),
            };
            let rows = [
                ("Driver", d.label()),
                (t!("Libreria"), lib.to_string()),
                (t!("Modello URL"), d.url_template.to_string()),
                (t!("Porta predefinita"), if d.default_port == 0 { "-".into() } else { d.default_port.to_string() }),
                (t!("Utente predefinito"), if d.default_user.is_empty() { "-".into() } else { d.default_user.to_string() }),
                (t!("Righe caricate per tabella"), "200".into()),
                (t!("Separatore istruzioni"), t!("; oppure una riga vuota").into()),
            ];
            section(ui, p, t!("Proprietà driver"), |ui| {
                egui::Grid::new("driverprops").num_columns(2).striped(true).spacing([24.0, 8.0]).show(ui, |ui| {
                    ui.label(RichText::new(t!("Nome")).font(semibold(13.0)));
                    ui.label(RichText::new(t!("Valore")).font(semibold(13.0)));
                    ui.end_row();
                    for (k, v) in rows {
                        ui.label(RichText::new(k).color(p.weak));
                        ui.label(v);
                        ui.end_row();
                    }
                });
            });
        }
    });
}

pub fn default_name(cfg: &ConnectionConfig) -> String {
    if cfg.kind.is_file() {
        let f = std::path::Path::new(&cfg.file_path).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
        if f.is_empty() { "SQLite".into() } else { f }
    } else if cfg.use_url {
        cfg.driver().name.to_string()
    } else if cfg.database.is_empty() {
        cfg.host.clone()
    } else {
        format!("{} ({})", cfg.database, cfg.host)
    }
}

#[cfg(test)]
mod ssl_tests {
    use super::*;

    fn new_wizard(driver: &str, host: &str) -> Wizard {
        let mut w = Wizard::new();
        w.cfg = ConnectionConfig::for_driver(crate::model::driver(driver));
        w.cfg.host = host.into();
        w
    }

    /// URL → Host: an encryption written in the address counts as the person's own choice (it
    /// isn't changed any more), other settings don't. It depends on the setting, not on how the
    /// note calls it.
    #[test]
    fn encryption_in_an_address_is_the_persons_choice() {
        use crate::connurl::Moved;
        let read = |query: &str| {
            let mut w = new_wizard("postgres", "");
            w.cfg.use_url = true;
            w.cfg.url = format!("postgresql://app@db.example.com:5432/vendite?{query}");
            w.set_use_url(false);
            let moved = match &w.mode_note {
                ModeNote::Moved(m) => m.clone(),
                _ => Vec::new(),
            };
            (w.ssl_touched, moved)
        };
        assert_eq!(read("sslmode=disable"), (true, vec![Moved::Ssl]));
        assert_eq!(read("connect_timeout=5"), (false, vec![Moved::Timeout]));
        assert_eq!(read("connect_timeout=5&sslmode=require"), (true, vec![Moved::Timeout, Moved::Ssl]));
    }

    /// New connections towards another computer: "Obbligatoria"; towards this one or through the
    /// tunnel: "Se disponibile". The person's own choice, and connections being edited, stay.
    #[test]
    fn new_remote_connections_require_encryption() {
        for d in ["postgres", "mysql"] {
            let mut w = new_wizard(d, "db.example.test");
            w.auto_ssl();
            assert_eq!(w.cfg.ssl_mode, "require", "{d}");
            assert!(!w.cfg.trust_server_cert, "{d}: the certificate is checked");
            w.cfg.host = "localhost".into();
            w.auto_ssl();
            assert_eq!(w.cfg.ssl_mode, "prefer", "{d}: back to the default while typing");
            w.cfg.host = "db.example.test".into();
            w.cfg.ssh.enabled = true;
            w.cfg.ssh.host = "ssh.example.test".into();
            w.auto_ssl();
            assert_eq!(w.cfg.ssl_mode, "prefer", "{d}: through the SSH tunnel");
            let mut w = new_wizard(d, "10.0.0.5");
            w.cfg.ssl_mode = "prefer".into();
            w.ssl_touched = true;
            w.auto_ssl();
            assert_eq!(w.cfg.ssl_mode, "prefer", "{d}: chosen by the person");
            let mut w = new_wizard(d, "10.0.0.5");
            w.editing = true;
            w.cfg.ssl_mode = "prefer".into();
            w.auto_ssl();
            assert_eq!(w.cfg.ssl_mode, "prefer", "{d}: an existing connection keeps its setting");
        }
        let mut w = new_wizard("sqlserver", "db.example.test");
        let before = w.cfg.ssl_mode.clone();
        w.auto_ssl();
        assert_eq!(w.cfg.ssl_mode, before, "SQL Server: unchanged");
        let mut w = new_wizard("postgres", "");
        w.cfg.use_url = true;
        w.cfg.url = "postgresql://u@db.example.test:5432/db".into();
        w.auto_ssl();
        assert_eq!(w.cfg.ssl_mode, "require", "an address written as URL");
    }

    /// "Continua questa volta" is asked again when the address or the encryption settings change.
    #[test]
    fn plain_consent_follows_address_and_encryption() {
        let base = new_wizard("mysql", "db.example.test").cfg;
        let f = base.plain_fingerprint();
        let mut c = base.clone();
        c.name = "altro nome".into();
        c.password = "cambiata".into();
        assert_eq!(c.plain_fingerprint(), f, "name and password don't matter");
        for change in [
            (|c: &mut ConnectionConfig| c.host = "db2.example.test".into()) as fn(&mut ConnectionConfig),
            |c| c.port = 3307,
            |c| c.ssl_mode = "require".into(),
            |c| c.trust_server_cert = true,
            |c| c.ca_file = "ca.pem".into(),
        ] {
            let mut c = base.clone();
            change(&mut c);
            assert_ne!(c.plain_fingerprint(), f);
        }
    }
}
