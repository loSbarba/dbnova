//! MongoDB document views: besides the table, documents can be read as a
//! list of cards with fields that open and close ("Elenco", in the spirit of MongoDB Compass) or
//! as coloured JSON. Each document can be edited as JSON, copied, cloned or deleted; the change
//! is written at once with the "Aggiorna" / "Inserisci" / "Elimina" button on the card.

use crate::db::DocOp;
use crate::icons::{self, Icon};
use crate::theme::Palette;
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, CornerRadius, FontId, Key, Margin, RichText, Sense, Stroke, Ui, vec2};
use serde_json::Value;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};

/// Top-level fields shown before "Mostra altri N campi".
const FIELDS_SHOWN: usize = 15;
/// Lines of a document shown in the JSON view before "Mostra tutto".
const JSON_LINES_SHOWN: usize = 40;

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum DocView {
    #[default]
    Table,
    List,
    Json,
}

impl DocView {
    pub fn key(self) -> &'static str {
        match self {
            DocView::Table => "tabella", // i18n:ok, the saved value
            DocView::List => "elenco",
            DocView::Json => "json",
        }
    }
    /// The saved choice; MongoDB collections open as a list until the person picks another view.
    pub fn from_key(s: &str) -> DocView {
        match s {
            "tabella" => DocView::Table, // i18n:ok, the saved value
            "json" => DocView::Json,
            _ => DocView::List,
        }
    }
}

/// A document open in the editor: `id` is its `_id` as JSON (None for a new document).
pub struct DocEdit {
    pub row: Option<usize>,
    pub id: Option<String>,
    pub text: String,
    pub started: bool,
    pub error: Option<String>,
    pub checked: bool,
}

#[derive(Default)]
pub struct DocState {
    pub edit: Option<DocEdit>,
    /// The document asking "elimina?" (row, _id as JSON).
    pub delete: Option<(usize, String)>,
    /// Open objects and arrays, as "row/path".
    pub open: HashSet<String>,
    /// Documents showing all their fields / lines.
    pub more: HashSet<usize>,
    /// Ctrl+S was pressed (the app's shortcut): save the open editor.
    pub save_now: bool,
    cache: Option<(u64, Vec<Value>)>,
}

impl DocState {
    /// Starts a new document (empty, or a copy of another without its `_id`).
    pub fn start_new(&mut self, text: String) {
        self.edit = Some(DocEdit { row: None, id: None, text, started: false, error: None, checked: false });
        self.delete = None;
    }
    /// Forget editors and questions (after a save or a reload).
    pub fn reset(&mut self) {
        self.edit = None;
        self.delete = None;
    }
}

pub struct Colors {
    pub key: Color32,
    pub string: Color32,
    pub number: Color32,
    pub boolean: Color32,
    pub null: Color32,
    pub special: Color32,
    pub punct: Color32,
}

pub fn colors(p: &Palette) -> Colors {
    if p.dark {
        Colors {
            key: Color32::from_rgb(226, 232, 240),
            string: Color32::from_rgb(134, 239, 172),
            number: Color32::from_rgb(147, 197, 253),
            boolean: Color32::from_rgb(216, 180, 254),
            null: Color32::from_rgb(148, 163, 184),
            special: Color32::from_rgb(253, 186, 116),
            punct: Color32::from_rgb(120, 130, 150),
        }
    } else {
        Colors {
            key: Color32::from_rgb(30, 41, 59),
            string: Color32::from_rgb(21, 128, 61),
            number: Color32::from_rgb(29, 78, 216),
            boolean: Color32::from_rgb(147, 51, 234),
            null: Color32::from_rgb(100, 116, 139),
            special: Color32::from_rgb(194, 65, 12),
            punct: Color32::from_rgb(120, 130, 150),
        }
    }
}

/// The three-way switch Elenco / JSON / Tabella. Returns true when the view changed.
pub fn view_switch(ui: &mut Ui, p: &Palette, view: &mut DocView, docs_available: bool) -> bool {
    let mut changed = false;
    egui::Frame::new()
        .fill(p.surface2)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::same(2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let mut items = vec![
                    (DocView::List, t!("Elenco"), t!("Un documento sotto l'altro, con oggetti e array che si aprono (come MongoDB Compass)")),
                    (DocView::Json, "JSON", t!("Ogni documento come testo JSON colorato")),
                    (DocView::Table, t!("Tabella"), t!("Un documento per riga, un campo per colonna")),
                ];
                // inside a right-to-left toolbar the buttons are placed from the right
                if ui.layout().prefer_right_to_left() {
                    items.reverse();
                }
                for (v, label, tip) in items {
                    let sel = *view == v;
                    let text = RichText::new(label).font(crate::theme::semibold(12.5)).color(if sel { Color32::WHITE } else { p.text });
                    let b = egui::Button::new(text)
                        .fill(if sel { p.accent } else { Color32::TRANSPARENT })
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(5))
                        .min_size(vec2(64.0, 22.0));
                    let enabled = docs_available || v == DocView::Table;
                    if ui.add_enabled(enabled, b).on_hover_text(tip).clicked() && !sel {
                        *view = v;
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// Coloured JSON (also accepts shell syntax such as `ObjectId("…")`).
pub fn json_job(text: &str, c: &Colors, font: FontId) -> LayoutJob {
    let mut job = LayoutJob::default();
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let n = chars.len();
    let at = |i: usize| if i < n { chars[i].0 } else { text.len() };
    let next_is_colon = |mut k: usize| {
        while k < n && chars[k].1.is_whitespace() {
            k += 1;
        }
        k < n && chars[k].1 == ':'
    };
    let push = |job: &mut LayoutJob, s: &str, col: Color32| job.append(s, 0.0, TextFormat::simple(font.clone(), col));
    let mut i = 0;
    while i < n {
        let ch = chars[i].1;
        if ch == '"' || ch == '\'' {
            let mut j = i + 1;
            while j < n {
                if chars[j].1 == '\\' {
                    j += 2;
                    continue;
                }
                if chars[j].1 == ch {
                    j += 1;
                    break;
                }
                j += 1;
            }
            let j = j.min(n);
            push(&mut job, &text[at(i)..at(j)], if next_is_colon(j) { c.key } else { c.string });
            i = j;
        } else if ch.is_ascii_digit() || (ch == '-' && i + 1 < n && chars[i + 1].1.is_ascii_digit()) {
            let mut j = i + 1;
            while j < n && (chars[j].1.is_ascii_digit() || ".eE+-".contains(chars[j].1)) {
                j += 1;
            }
            push(&mut job, &text[at(i)..at(j)], c.number);
            i = j;
        } else if ch.is_alphabetic() || ch == '_' || ch == '$' {
            let mut j = i + 1;
            while j < n && (chars[j].1.is_alphanumeric() || chars[j].1 == '_' || chars[j].1 == '$') {
                j += 1;
            }
            let word = &text[at(i)..at(j)];
            let col = match word {
                "true" | "false" => c.boolean,
                "null" | "undefined" => c.null,
                _ if next_is_colon(j) => c.key,
                _ => c.special,
            };
            push(&mut job, word, col);
            i = j;
        } else {
            let mut j = i + 1;
            while j < n {
                let d = chars[j].1;
                if d == '"' || d == '\'' || d.is_alphanumeric() || d == '_' || d == '$' || (d == '-' && j + 1 < n && chars[j + 1].1.is_ascii_digit()) {
                    break;
                }
                j += 1;
            }
            push(&mut job, &text[at(i)..at(j)], c.punct);
            i = j;
        }
    }
    job
}

/// Extended-JSON wrappers shown the way the shell writes them: (text, type).
fn special(v: &Value) -> Option<(String, &'static str)> {
    let o = v.as_object()?;
    if o.len() != 1 {
        return None;
    }
    let (k, x) = o.iter().next()?;
    let s = |x: &Value| x.as_str().map(str::to_string).unwrap_or_else(|| x.to_string());
    Some(match k.as_str() {
        "$oid" => (format!("ObjectId('{}')", s(x)), "ObjectId"),
        "$date" => {
            let t = match x {
                Value::Object(m) => m.get("$numberLong").map(s).unwrap_or_else(|| x.to_string()),
                other => s(other),
            };
            (t, "Date")
        }
        "$numberLong" => (s(x), "Int64"),
        "$numberInt" => (s(x), "Int32"),
        "$numberDouble" => (s(x), "Double"),
        "$numberDecimal" => (format!("{}", s(x)), "Decimal128"),
        "$binary" => {
            let b64 = x.get("base64").map(s).unwrap_or_default();
            let short: String = b64.chars().take(24).collect();
            let more = if b64.chars().count() > 24 { "…" } else { "" };
            (format!("Binary('{short}{more}')"), "Binary")
        }
        "$timestamp" => (format!("Timestamp({}, {})", x.get("t").map(s).unwrap_or_default(), x.get("i").map(s).unwrap_or_default()), "Timestamp"),
        "$regularExpression" => (format!("/{}/{}", x.get("pattern").map(s).unwrap_or_default(), x.get("options").map(s).unwrap_or_default()), "RegExp"),
        "$minKey" => ("MinKey".into(), "MinKey"),
        "$maxKey" => ("MaxKey".into(), "MaxKey"),
        "$undefined" => ("undefined".into(), "Undefined"),
        "$symbol" => (s(x), "Symbol"),
        "$code" => (s(x), "Code"),
        _ => return None,
    })
}

fn summary(v: &Value) -> (String, &'static str) {
    match v {
        Value::Object(m) => (if m.len() == 1 { t!("Object · 1 campo").to_string() } else { tf!("Object · {n} campi", n = m.len()) }, "Object"),
        Value::Array(a) => (format!("Array ({})", a.len()), "Array"),
        _ => (String::new(), ""),
    }
}

fn is_container(v: &Value) -> bool {
    special(v).is_none() && (v.is_object() || v.is_array())
}

/// One field line: arrow (objects and arrays), name, value; open containers show their fields below.
#[allow(clippy::too_many_arguments)]
fn field(ui: &mut Ui, p: &Palette, c: &Colors, key: &str, v: &Value, depth: usize, path: &str, open: &mut HashSet<String>, idn: egui::Id) {
    let container = is_container(v);
    let is_open = container && open.contains(path);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.add_space(depth as f32 * 18.0);
        if container {
            let (rect, resp) = ui.allocate_exact_size(vec2(14.0, 18.0), Sense::click());
            let col = if resp.hovered() { p.accent } else { p.weak };
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, if is_open { "▾" } else { "▸" }, FontId::proportional(13.0), col);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                if is_open {
                    open.remove(path);
                } else {
                    open.insert(path.to_string());
                }
            }
        } else {
            ui.add_space(14.0);
        }
        let k = ui.add(egui::Label::new(RichText::new(key).font(crate::theme::semibold(13.0)).color(c.key)).sense(Sense::click()));
        if container && k.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            if is_open {
                open.remove(path);
            } else {
                open.insert(path.to_string());
            }
        }
        ui.label(RichText::new(":").color(c.punct));
        let (text, color, ty) = match v {
            _ if special(v).is_some() => {
                let (t, ty) = special(v).unwrap_or_default();
                let numeric = matches!(ty, "Int64" | "Int32" | "Double" | "Decimal128");
                (t, if numeric { c.number } else { c.special }, ty)
            }
            Value::String(s) => {
                let one: String = s.chars().take(400).collect::<String>().replace('\n', " ⏎ ");
                let more = if s.chars().count() > 400 { "…" } else { "" };
                (format!("\"{one}{more}\""), c.string, "String")
            }
            Value::Number(n) => (n.to_string(), c.number, if n.is_f64() { "Double" } else { "Int32" }),
            Value::Bool(b) => (b.to_string(), c.boolean, "Boolean"),
            Value::Null => ("null".into(), c.null, "Null"),
            _ => {
                let (t, ty) = summary(v);
                (t, p.weak, ty)
            }
        };
        let font = if container { FontId::proportional(12.5) } else { FontId::monospace(13.0) };
        let r = ui.add(egui::Label::new(RichText::new(text).font(font).color(color)).truncate());
        r.on_hover_text(ty);
    });
    if is_open {
        match v {
            Value::Object(m) => {
                for (k, x) in m {
                    field(ui, p, c, k, x, depth + 1, &format!("{path}.{k}"), open, idn);
                }
            }
            Value::Array(a) => {
                for (i, x) in a.iter().enumerate() {
                    field(ui, p, c, &i.to_string(), x, depth + 1, &format!("{path}.{i}"), open, idn);
                }
            }
            _ => {}
        }
    }
}

fn hash_docs(docs: &[String]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    docs.hash(&mut h);
    h.finish()
}

/// The `_id` of a document as JSON text, if it has one.
fn id_of(v: &Value) -> Option<String> {
    v.get("_id").map(|x| x.to_string())
}

fn without_id(v: &Value) -> String {
    let mut v = v.clone();
    if let Value::Object(m) = &mut v {
        m.remove("_id");
    }
    serde_json::to_string_pretty(&v).unwrap_or_else(|_| "{}".into())
}

fn check(text: &str) -> Option<String> {
    match crate::db::mongo::parse_doc_text(text) {
        Ok(_) => None,
        Err(e) => Some(e),
    }
}

/// The JSON editor of a document. Returns Some(text) when "Aggiorna"/"Inserisci" is pressed,
/// and sets `cancel` on "Annulla" or Esc.
#[allow(clippy::too_many_arguments)]
fn editor(ui: &mut Ui, p: &Palette, c: &Colors, e: &mut DocEdit, id: egui::Id, busy: bool, save_now: bool, sql: bool, cancel: &mut bool) -> Option<String> {
    let mut submit = None;
    let te_id = id.with("doctext");
    let pal_font = FontId::monospace(13.0);
    let colors = Colors { key: c.key, string: c.string, number: c.number, boolean: c.boolean, null: c.null, special: c.special, punct: c.punct };
    let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
        let mut job = json_job(buf.as_str(), &colors, pal_font.clone());
        job.wrap.max_width = wrap;
        ui.ctx().fonts_mut(|f| f.layout_job(job))
    };
    let focused = ui.memory(|m| m.has_focus(te_id));
    if focused && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
        *cancel = true;
    }
    let save_key = save_now || (focused && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::S) || i.consume_key(egui::Modifiers::COMMAND, Key::Enter)));
    let rows = e.text.lines().count().clamp(4, 40);
    let r = ui.add(
        egui::TextEdit::multiline(&mut e.text)
            .id(te_id)
            .code_editor()
            .desired_width(f32::INFINITY)
            .desired_rows(rows)
            .margin(Margin::same(8))
            .layouter(&mut layouter),
    );
    if !e.started {
        r.request_focus();
        e.started = true;
    }
    if r.changed() || !e.checked {
        e.error = check(&e.text);
        e.checked = true;
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        match &e.error {
            Some(err) => {
                let short: String = err.lines().next().unwrap_or("").chars().take(140).collect();
                ui.label(RichText::new(format!("⚠ {short}")).small().color(p.err));
            }
            None if sql => {
                ui.label(RichText::new(crate::theme::kbd(t!("Un campo per colonna · null = NULL · poi Salva (Ctrl+S) scrive nel database · Esc annulla"))).small().color(p.weak));
            }
            None => {
                ui.label(RichText::new(crate::theme::kbd(t!("JSON o sintassi della shell: ObjectId(\"…\"), ISODate(\"…\"), chiavi senza virgolette · Ctrl+S salva · Esc annulla"))).small().color(p.weak));
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let label = match (e.row.is_some(), sql) {
                (true, false) => tc!("documento", "Aggiorna"),
                (false, false) => t!("Inserisci"),
                (true, true) => t!("Applica"),
                (false, true) => t!("Aggiungi riga"),
            };
            let tip = crate::theme::kbd(if sql { t!("Mette la modifica tra quelle da salvare (Salva / Ctrl+S)") } else { t!("Scrive il documento nel database") });
            let ok = e.error.is_none() && !busy;
            let b = egui::Button::new(RichText::new(label).color(Color32::WHITE)).fill(if ok { p.ok } else { p.weak });
            if ui.add_enabled(ok, b).on_hover_text(tip).clicked() || (save_key && ok) {
                submit = Some(e.text.clone());
            }
            if ui.button(t!("Annulla")).clicked() {
                *cancel = true;
            }
        });
    });
    submit
}

/// State of a SQL row shown as a card: changes wait in the grid edits until Salva (Ctrl+S).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mark {
    None,
    Changed,
    New,
    Deleted,
}

/// SQL tables in the List / JSON view: one card per row (row number as its key), the key
/// columns left out of a clone, and each row's pending state.
pub struct Rows<'a> {
    pub marks: &'a [Mark],
    pub key_cols: &'a [String],
}

/// How the cards behave: `writable` (otherwise only Copy), `busy` (a save is running),
/// `rows` for SQL tables (None: MongoDB documents, written at once by `_id`).
pub struct Opts<'a> {
    pub writable: bool,
    pub busy: bool,
    pub rows: Option<Rows<'a>>,
}

/// Draws `raw` (one JSON object per document or row) in the List or JSON view.
/// Returns a change: for MongoDB to write now, for SQL rows to add to the pending edits
/// (`id` is then the row number).
#[allow(clippy::too_many_arguments)]
pub fn show(ui: &mut Ui, p: &Palette, raw: &[String], view: DocView, search: &str, st: &mut DocState, id: egui::Id, o: &Opts) -> Option<DocOp> {
    let (writable, busy) = (o.writable, o.busy);
    let sql = o.rows.is_some();
    let h = hash_docs(raw);
    if st.cache.as_ref().map(|c| c.0) != Some(h) {
        let parsed = raw.iter().map(|d| serde_json::from_str(d).unwrap_or(Value::String(d.clone()))).collect();
        st.cache = Some((h, parsed));
    }
    let docs = st.cache.as_ref().map(|c| c.1.clone()).unwrap_or_default();
    let c = colors(p);
    let needle = search.to_lowercase();
    let mut op = None;
    let card_fill = p.surface;
    let del_fill = if p.dark { Color32::from_rgb(70, 28, 28) } else { Color32::from_rgb(254, 236, 236) };
    let new_fill = if p.dark { Color32::from_rgb(20, 52, 34) } else { Color32::from_rgb(240, 253, 244) };
    let changed_fill = if p.dark { Color32::from_rgb(60, 50, 20) } else { Color32::from_rgb(255, 251, 235) };
    let save_now = std::mem::take(&mut st.save_now);
    // words: MongoDB documents or SQL rows
    let new_title = if sql { t!("Nuova riga") } else { t!("Nuovo documento") };
    let edit_label = if sql { t!("Modifica riga") } else { t!("Modifica documento") };
    let delete_label = if sql { t!("Elimina riga") } else { t!("Elimina documento") };
    let clone_text = |v: &Value| -> String {
        match &o.rows {
            Some(r) => {
                let mut v = v.clone();
                if let Value::Object(m) = &mut v {
                    for k in r.key_cols {
                        m.remove(k);
                    }
                }
                crate::db::mongo::pretty_json(&v)
            }
            None => without_id(v),
        }
    };

    egui::ScrollArea::vertical().id_salt(id.with("docs")).auto_shrink(false).show(ui, |ui| {
        ui.add_space(6.0);
        // a new document / row (Inserisci / Clona) is edited in a card at the top
        if st.edit.as_ref().map(|e| e.row.is_none()).unwrap_or(false) {
            let mut cancel = false;
            egui::Frame::new()
                .fill(card_fill)
                .stroke(Stroke::new(1.5, p.ok))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(10))
                .outer_margin(Margin { left: 10, right: 10, top: 4, bottom: 6 })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(new_title).font(crate::theme::semibold(13.5)).color(p.ok));
                    ui.add_space(4.0);
                    if let Some(e) = st.edit.as_mut() {
                        if let Some(text) = editor(ui, p, &c, e, id.with("new"), busy, save_now, sql, &mut cancel) {
                            op = Some(DocOp::Insert { doc: text });
                        }
                    }
                });
            if cancel || (sql && op.is_some()) {
                st.edit = None;
            }
        }
        if docs.is_empty() {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(if sql { t!("Nessuna riga") } else { t!("Nessun documento") }).font(crate::theme::semibold(15.0)).color(p.text));
                let hint = match (writable, sql) {
                    (true, true) => t!("Premi «Aggiungi riga» per aggiungerne una."),
                    (true, false) => t!("Premi «Inserisci documento» per aggiungerne uno."),
                    _ => t!("Non c'è niente da mostrare."),
                };
                ui.label(RichText::new(hint).color(p.weak));
            });
        }
        let mut shown = 0usize;
        for (i, v) in docs.iter().enumerate() {
            if !needle.is_empty() && !raw.get(i).map(|d| d.to_lowercase().contains(&needle)).unwrap_or(false) {
                continue;
            }
            shown += 1;
            let mark = o.rows.as_ref().and_then(|r| r.marks.get(i).copied()).unwrap_or(Mark::None);
            let doc_id = if sql { Some(i.to_string()) } else { id_of(v) };
            let editing = st.edit.as_ref().map(|e| e.row == Some(i)).unwrap_or(false);
            let deleting = mark == Mark::Deleted || st.delete.as_ref().map(|d| d.0 == i).unwrap_or(false);
            let can_change = writable && doc_id.is_some();
            let mut cancel = false;
            let (fill, stroke) = if deleting {
                (del_fill, Stroke::new(1.5, p.err))
            } else if editing {
                (card_fill, Stroke::new(1.5, p.accent))
            } else {
                match mark {
                    Mark::New => (new_fill, Stroke::new(1.5, p.ok)),
                    Mark::Changed => (changed_fill, Stroke::new(1.5, p.folder)),
                    _ => (card_fill, Stroke::new(1.0, p.border)),
                }
            };
            let frame = egui::Frame::new()
                .fill(fill)
                .stroke(stroke)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin { left: 12, right: 8, top: 4, bottom: 8 })
                .outer_margin(Margin { left: 10, right: 10, top: 4, bottom: 4 });
            let resp = frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                // header: number on the left, actions on the right
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("#{}", i + 1)).small().color(p.weak));
                    if editing {
                        ui.label(RichText::new(if sql { t!("modifica della riga") } else { t!("modifica del documento") }).small().color(p.accent));
                    } else {
                        match mark {
                            Mark::New => {
                                ui.label(RichText::new(t!("nuova · da salvare")).small().color(p.ok));
                            }
                            Mark::Changed => {
                                ui.label(RichText::new(t!("modificata · da salvare")).small().color(p.folder));
                            }
                            _ => {}
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        if editing || deleting {
                            return;
                        }
                        let tip_no = if !writable {
                            if sql { t!("Questa tabella non si può modificare qui") } else { t!("Questi documenti vengono da un comando: aprili dalla raccolta per modificarli") }
                        } else {
                            t!("Il documento non ha _id")
                        };
                        let tip_clone = if sql { t!("Clona: nuova riga con gli stessi valori") } else { t!("Clona: nuovo documento con gli stessi campi") };
                        let tip_copy = if sql { t!("Copia la riga (JSON)") } else { t!("Copia il documento (JSON)") };
                        if icons::tool_button(ui, Icon::Delete, "", if can_change { delete_label } else { tip_no }, p, can_change && !busy).clicked() {
                            if sql {
                                op = doc_id.clone().map(|d| DocOp::Delete { id: d });
                            } else {
                                st.delete = doc_id.clone().map(|d| (i, d));
                            }
                            st.edit = None;
                        }
                        if icons::tool_button(ui, Icon::Plus, "", if writable { tip_clone } else { tip_no }, p, writable && !busy).clicked() {
                            st.start_new(clone_text(v));
                        }
                        if icons::tool_button(ui, Icon::Copy, "", tip_copy, p, true).clicked() {
                            ui.ctx().copy_text(raw.get(i).cloned().unwrap_or_default());
                        }
                        if icons::tool_button(ui, Icon::Edit, "", if can_change { edit_label } else { tip_no }, p, can_change && !busy).clicked() {
                            st.edit = Some(DocEdit { row: Some(i), id: doc_id.clone(), text: raw.get(i).cloned().unwrap_or_default(), started: false, error: None, checked: false });
                            st.delete = None;
                        }
                    });
                });
                if editing {
                    if let Some(e) = st.edit.as_mut() {
                        if let Some(text) = editor(ui, p, &c, e, id.with(("edit", i)), busy, save_now, sql, &mut cancel) {
                            if let Some(did) = e.id.clone() {
                                op = Some(DocOp::Replace { id: did, doc: text });
                            }
                        }
                    }
                    if sql && op.is_some() {
                        cancel = true;
                    }
                    return;
                }
                match view {
                    DocView::Json => {
                        let text = raw.get(i).cloned().unwrap_or_default();
                        let lines = text.lines().count();
                        let all = st.more.contains(&i);
                        let shown_text = if all || lines <= JSON_LINES_SHOWN { text.clone() } else { text.lines().take(JSON_LINES_SHOWN).collect::<Vec<_>>().join("\n") };
                        let job = json_job(&shown_text, &c, FontId::monospace(13.0));
                        ui.add(egui::Label::new(job).selectable(true));
                        if lines > JSON_LINES_SHOWN {
                            let t = if all { t!("Mostra meno").to_string() } else { tf!("Mostra tutto ({n} righe)", n = lines) };
                            if ui.link(RichText::new(t).small()).clicked() {
                                if all {
                                    st.more.remove(&i);
                                } else {
                                    st.more.insert(i);
                                }
                            }
                        }
                    }
                    _ => {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.spacing_mut().interact_size.y = 20.0;
                        if let Value::Object(m) = v {
                            let all = st.more.contains(&i);
                            for (n, (k, x)) in m.iter().enumerate() {
                                if !all && n >= FIELDS_SHOWN {
                                    break;
                                }
                                field(ui, p, &c, k, x, 0, &format!("{i}/{k}"), &mut st.open, id);
                            }
                            if m.len() > FIELDS_SHOWN {
                                ui.add_space(2.0);
                                let t = match (all, m.len() - FIELDS_SHOWN) {
                                    (true, _) => t!("Mostra meno campi").to_string(),
                                    (false, 1) => t!("Mostra 1 altro campo").to_string(),
                                    (false, n) => tf!("Mostra altri {n} campi", n = n),
                                };
                                if ui.link(RichText::new(t).small()).clicked() {
                                    if all {
                                        st.more.remove(&i);
                                    } else {
                                        st.more.insert(i);
                                    }
                                }
                            }
                        } else {
                            ui.label(RichText::new(raw.get(i).cloned().unwrap_or_default()).monospace());
                        }
                    }
                }
                if deleting {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if sql {
                            // SQL: marked like in the grid, deleted with Salva (Ctrl+S)
                            ui.label(RichText::new(crate::theme::kbd(t!("Riga da eliminare: si elimina con Salva (Ctrl+S)"))).color(p.err));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.add_enabled(!busy, egui::Button::new(t!("Ripristina"))).clicked() {
                                    op = doc_id.clone().map(|d| DocOp::Delete { id: d });
                                }
                            });
                            return;
                        }
                        ui.label(RichText::new(t!("Documento segnato per l'eliminazione")).color(p.err));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let b = egui::Button::new(RichText::new(t!("Elimina")).color(Color32::WHITE)).fill(p.err);
                            if ui.add_enabled(!busy, b).on_hover_text(t!("Elimina il documento dal database")).clicked() {
                                if let Some((_, did)) = st.delete.clone() {
                                    op = Some(DocOp::Delete { id: did });
                                }
                            }
                            if ui.button(t!("Annulla")).clicked() {
                                st.delete = None;
                            }
                        });
                    });
                }
            });
            if cancel {
                st.edit = None;
            }
            // right click: the same actions
            if !editing {
                resp.response.context_menu(|ui| {
                    if ui.add_enabled(can_change && !deleting, egui::Button::new(edit_label)).clicked() {
                        st.edit = Some(DocEdit { row: Some(i), id: doc_id.clone(), text: raw.get(i).cloned().unwrap_or_default(), started: false, error: None, checked: false });
                        st.delete = None;
                        ui.close();
                    }
                    if ui.button(if sql { t!("Copia riga") } else { t!("Copia documento") }).clicked() {
                        ui.ctx().copy_text(raw.get(i).cloned().unwrap_or_default());
                        ui.close();
                    }
                    if ui.add_enabled(writable, egui::Button::new(if sql { t!("Clona riga") } else { t!("Clona documento") })).clicked() {
                        st.start_new(clone_text(v));
                        ui.close();
                    }
                    let del_label = if sql && deleting { t!("Ripristina riga") } else { delete_label };
                    if ui.add_enabled(can_change, egui::Button::new(del_label)).clicked() {
                        if sql {
                            op = doc_id.clone().map(|d| DocOp::Delete { id: d });
                        } else {
                            st.delete = doc_id.clone().map(|d| (i, d));
                        }
                        st.edit = None;
                        ui.close();
                    }
                    if view == DocView::List {
                        ui.separator();
                        if ui.button(t!("Apri tutti i campi")).clicked() {
                            open_all(&mut st.open, &format!("{i}"), v);
                            ui.close();
                        }
                        if ui.button(t!("Chiudi tutti i campi")).clicked() {
                            let pre = format!("{i}/");
                            st.open.retain(|k| !k.starts_with(&pre));
                            ui.close();
                        }
                    }
                });
            }
        }
        if !needle.is_empty() && shown == 0 && !docs.is_empty() {
            ui.add_space(20.0);
            ui.vertical_centered(|ui| ui.label(RichText::new(t!("Niente contiene il testo cercato")).color(p.weak)));
        }
        ui.add_space(8.0);
    });
    op
}

/// SQL rows as JSON objects for the List / JSON view: numbers as numbers, NULL as null,
/// the rest as text (values like "00123" stay text).
pub fn row_json(columns: &[String], values: impl Iterator<Item = Option<String>>) -> String {
    let mut m = serde_json::Map::new();
    for (c, v) in columns.iter().zip(values) {
        m.insert(c.clone(), crate::db::export::json_value(&v));
    }
    crate::db::mongo::pretty_json(&Value::Object(m))
}

/// The cell values of a row typed in the editor (JSON or shell-style): column → value.
/// `null` becomes NULL, text stays as typed, numbers and true/false as written.
pub fn row_values(text: &str) -> Result<Vec<(String, Option<String>)>, String> {
    let json = crate::db::shell::js_to_json(text).map_err(|e| tf!("Riga non valida: {errore}", errore = e))?;
    let v: Value = serde_json::from_str(&json).map_err(|e| tf!("Riga non valida: {errore}", errore = e))?;
    let Value::Object(m) = v else { return Err(t!("Attesa una riga { colonna: valore }").into()) };
    Ok(m.into_iter()
        .map(|(k, x)| {
            let s = match x {
                Value::Null => None,
                Value::String(s) => Some(s),
                other => Some(other.to_string()),
            };
            (k, s)
        })
        .collect())
}

fn open_all(open: &mut HashSet<String>, base: &str, v: &Value) {
    let walk = |k: String, x: &Value, open: &mut HashSet<String>| {
        if is_container(x) {
            open.insert(k.clone());
            open_all(open, &k, x);
        }
    };
    // top level paths are "row/key", deeper ones "row/key.sub"
    let sep = if base.contains('/') { "." } else { "/" };
    match v {
        Value::Object(m) => {
            for (k, x) in m {
                walk(format!("{base}{sep}{k}"), x, open);
            }
        }
        Value::Array(a) => {
            for (i, x) in a.iter().enumerate() {
                walk(format!("{base}{sep}{i}"), x, open);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_extended_json_like_the_shell() {
        let v: Value = serde_json::from_str(r#"{"$oid":"5f1d7f3e2b8c9a0012345678"}"#).unwrap();
        assert_eq!(special(&v).unwrap(), ("ObjectId('5f1d7f3e2b8c9a0012345678')".to_string(), "ObjectId"));
        let v: Value = serde_json::from_str(r#"{"$numberLong":"9000000000"}"#).unwrap();
        assert_eq!(special(&v).unwrap().1, "Int64");
        let v: Value = serde_json::from_str(r#"{"a":1,"b":[1,2]}"#).unwrap();
        assert!(special(&v).is_none() && is_container(&v));
        assert_eq!(summary(&v["b"]).0, "Array (2)");
    }

    #[test]
    fn opens_every_nested_field() {
        let v: Value = serde_json::from_str(r#"{"a":{"b":{"c":1}},"l":[{"x":1}],"n":2}"#).unwrap();
        let mut open = HashSet::new();
        open_all(&mut open, "0", &v);
        for k in ["0/a", "0/a.b", "0/l", "0/l.0"] {
            assert!(open.contains(k), "{k}: {open:?}");
        }
        assert_eq!(open.len(), 4);
    }

    #[test]
    fn colours_keys_and_values() {
        let c = Colors {
            key: Color32::RED,
            string: Color32::GREEN,
            number: Color32::BLUE,
            boolean: Color32::YELLOW,
            null: Color32::GRAY,
            special: Color32::BROWN,
            punct: Color32::BLACK,
        };
        let job = json_job("{ \"a\": \"x\", b: 12, \"c\": true, d: ObjectId(\"1\") }", &c, FontId::monospace(12.0));
        let parts: Vec<(String, Color32)> = job.sections.iter().map(|s| (job.text[s.byte_range.start.0..s.byte_range.end.0].to_string(), s.format.color)).collect();
        assert!(parts.contains(&("\"a\"".into(), Color32::RED)));
        assert!(parts.contains(&("\"x\"".into(), Color32::GREEN)));
        assert!(parts.contains(&("b".into(), Color32::RED)));
        assert!(parts.contains(&("12".into(), Color32::BLUE)));
        assert!(parts.contains(&("true".into(), Color32::YELLOW)));
        assert!(parts.contains(&("ObjectId".into(), Color32::BROWN)));
    }
}
