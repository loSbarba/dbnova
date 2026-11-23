//! Editor SQL > Formatta: SQL (a capo prima delle clausole principali, rientri) e comandi /
//! documenti MongoDB (JSON con rientri).
//!
//! Il testo viene diviso in token con le regole del dialetto (backtick MySQL, parentesi quadre
//! SQL Server, stringhe $$…$$ PostgreSQL, E'…', commenti): il formattatore cambia solo gli spazi
//! fra i token e, se richiesto, le maiuscole delle parole chiave. Prima di restituire il risultato
//! lo rilegge: se i token (o il modo in cui Dbnova divide le istruzioni) non sono gli stessi, il
//! testo non viene toccato e torna un messaggio.

use crate::model::DriverKind;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Dialect {
    Generic,
    MySql,
    Postgres,
    SqlServer,
    Sqlite,
}

impl Dialect {
    pub fn of(k: DriverKind) -> Dialect {
        match k {
            DriverKind::MySql => Dialect::MySql,
            DriverKind::Postgres => Dialect::Postgres,
            DriverKind::SqlServer => Dialect::SqlServer,
            DriverKind::Sqlite | DriverKind::Csv => Dialect::Sqlite,
            DriverKind::MongoDb => Dialect::Generic,
        }
    }
}

/// Parole chiave: MAIUSCOLE, minuscole o come sono scritte.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum KwCase {
    Upper,
    Lower,
    Keep,
}

impl KwCase {
    /// The setting saved in connections.json: "maiuscole", "minuscole" or "invariate".
    pub fn from_setting(s: &str) -> KwCase {
        match s {
            "minuscole" => KwCase::Lower,
            "invariate" => KwCase::Keep,
            _ => KwCase::Upper,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub case: KwCase,
    /// spaces per level (2 or 4)
    pub indent: usize,
}

pub const CHANGED: &str = "Formattazione non applicata: avrebbe cambiato il significato del testo, che è rimasto com'è.";
const UNBALANCED: &str = "Formattazione non applicata: le parentesi non sono bilanciate.";

// ------------------------------------------------------------------------------------- tokens

#[derive(Clone, Copy, PartialEq, Debug)]
enum K {
    Word,
    /// "name", `name`, [name]
    Quoted,
    /// strings, $$…$$, regular expressions (MongoDB)
    Str,
    Num,
    LineComment,
    BlockComment,
    Op,
    Punct,
}

#[derive(Clone, Debug)]
struct Tok {
    k: K,
    text: String,
    /// line breaks before the token
    nl: usize,
    /// any white space before the token
    ws: bool,
    /// the white space at the start of its line, when the token starts a line
    lead: String,
}

impl Tok {
    fn is(&self, k: K, text: &str) -> bool {
        self.k == k && self.text == text
    }
    fn punct(&self, text: &str) -> bool {
        self.is(K::Punct, text)
    }
    fn comment(&self) -> bool {
        matches!(self.k, K::LineComment | K::BlockComment)
    }
    fn upper(&self) -> String {
        if self.k == K::Word { self.text.to_ascii_uppercase() } else { String::new() }
    }
}

/// Index after a quoted text that starts at `i` (just after the opening quote). `q` doubled
/// stays inside; with `backslash` a backslash escapes the next character.
fn end_quote(c: &[char], mut i: usize, q: char, backslash: bool) -> usize {
    let n = c.len();
    while i < n {
        if backslash && c[i] == '\\' {
            i += 2;
            continue;
        }
        if c[i] == q {
            if i + 1 < n && c[i + 1] == q {
                i += 2;
                continue;
            }
            return i + 1;
        }
        i += 1;
    }
    n
}

fn line_end(c: &[char], mut i: usize) -> usize {
    while i < c.len() && c[i] != '\n' {
        i += 1;
    }
    // a Windows line end stays white space
    if i > 0 && i <= c.len() && c.get(i - 1) == Some(&'\r') { i - 1 } else { i }
}

fn block_end(c: &[char], i: usize) -> usize {
    let mut j = i + 2;
    while j + 1 < c.len() && !(c[j] == '*' && c[j + 1] == '/') {
        j += 1;
    }
    (j + 2).min(c.len())
}

fn number_end(c: &[char], mut i: usize) -> usize {
    while i < c.len() {
        let ch = c[i];
        if (ch == 'e' || ch == 'E') && i + 1 < c.len() && (c[i + 1] == '+' || c[i + 1] == '-') {
            i += 2;
        } else if ch.is_alphanumeric() || ch == '_' || ch == '.' {
            i += 1;
        } else {
            break;
        }
    }
    i
}

fn is_ident(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '$'
}

/// Splits SQL into tokens with the dialect's rules.
fn lex_sql(src: &str, d: Dialect) -> Vec<Tok> {
    let c: Vec<char> = src.chars().collect();
    let n = c.len();
    let at = |i: usize| c.get(i).copied().unwrap_or('\0');
    let mut out: Vec<Tok> = Vec::new();
    let (mut nl, mut ws, mut lead) = (0usize, false, String::new());
    let mut i = 0;
    while i < n {
        let ch = c[i];
        if ch.is_whitespace() {
            ws = true;
            if ch == '\n' {
                nl += 1;
                lead.clear();
            } else if ch != '\r' {
                lead.push(ch);
            }
            i += 1;
            continue;
        }
        let start = i;
        let prev_ident = i > 0 && (is_ident(c[i - 1]) || c[i - 1] == '"' || c[i - 1] == '`' || c[i - 1] == ']' || c[i - 1] == ')');
        let k;
        if (ch == '-' && at(i + 1) == '-') || (ch == '#' && d == Dialect::MySql) {
            i = line_end(&c, i);
            k = K::LineComment;
        } else if ch == '/' && at(i + 1) == '*' {
            i = block_end(&c, i);
            k = K::BlockComment;
        } else if ch == '\'' {
            i = end_quote(&c, i + 1, '\'', d == Dialect::MySql);
            k = K::Str;
        } else if matches!(ch, 'n' | 'N' | 'e' | 'E' | 'b' | 'B' | 'x' | 'X') && at(i + 1) == '\'' && !prev_ident {
            // N'…', E'…' (backslash escapes), B'…', X'…'
            i = end_quote(&c, i + 2, '\'', d == Dialect::MySql || ch == 'e' || ch == 'E');
            k = K::Str;
        } else if ch == '"' {
            i = end_quote(&c, i + 1, '"', d == Dialect::MySql);
            k = if d == Dialect::MySql { K::Str } else { K::Quoted };
        } else if ch == '`' {
            i = end_quote(&c, i + 1, '`', false);
            k = K::Quoted;
        } else if ch == '[' && matches!(d, Dialect::SqlServer | Dialect::Sqlite | Dialect::Generic) {
            i = end_quote(&c, i + 1, ']', false);
            k = K::Quoted;
        } else if ch == '$' && d == Dialect::Postgres && (at(i + 1) == '$' || (at(i + 1).is_alphabetic() || at(i + 1) == '_')) && dollar_tag(&c, i).is_some() {
            let tag = dollar_tag(&c, i).unwrap_or_default();
            let tc: Vec<char> = tag.chars().collect();
            let mut j = i + tc.len();
            while j < n && !c[j..].starts_with(&tc) {
                j += 1;
            }
            i = (j + tc.len()).min(n);
            k = K::Str;
        } else if ch.is_ascii_digit() || (ch == '.' && at(i + 1).is_ascii_digit() && !prev_ident) {
            i = number_end(&c, i + 1);
            k = K::Num;
        } else if (is_ident(ch) && ch != '$')
            || (ch == '$' && (is_ident(at(i + 1))))
            || (ch == '@' && d != Dialect::Postgres && (is_ident(at(i + 1)) || at(i + 1) == '@'))
            || (ch == '#' && d == Dialect::SqlServer && (is_ident(at(i + 1)) || at(i + 1) == '#'))
        {
            i += 1;
            while i < n && (c[i] == '@' || c[i] == '#') && i == start + 1 {
                i += 1;
            }
            while i < n && is_ident(c[i]) {
                i += 1;
            }
            k = K::Word;
        } else if "(),;.[]{}".contains(ch) {
            i += 1;
            k = K::Punct;
        } else if ch == '?' {
            i += 1;
            k = K::Op;
        } else if ch == ':' {
            i += if at(i + 1) == ':' || at(i + 1) == '=' { 2 } else { 1 };
            k = K::Op;
        } else {
            let ops = if d == Dialect::Postgres { "+-*/<>=~!%^&|@#" } else { "+-*/<>=~!%^&|" };
            i += 1;
            while i < n && ops.contains(c[i]) && !(c[i] == '-' && at(i + 1) == '-') && !(c[i] == '/' && at(i + 1) == '*') {
                i += 1;
            }
            k = K::Op;
        }
        out.push(Tok { k, text: c[start..i].iter().collect(), nl, ws: ws || out.is_empty(), lead: std::mem::take(&mut lead) });
        nl = 0;
        ws = false;
    }
    out
}

/// "$$" or "$tag$" starting at `i`.
fn dollar_tag(c: &[char], i: usize) -> Option<String> {
    let mut j = i + 1;
    while j < c.len() && (c[j].is_alphanumeric() || c[j] == '_') {
        j += 1;
    }
    if j < c.len() && c[j] == '$' && !c.get(i + 1).is_some_and(|x| x.is_ascii_digit()) { Some(c[i..=j].iter().collect()) } else { None }
}

// ----------------------------------------------------------------------------------- keywords

/// Words whose case may change (and the only words that may differ in case after formatting).
const KEYWORDS: &[&str] = &[
    "ADD", "ALL", "ALTER", "ANALYZE", "AND", "ANY", "APPLY", "AS", "ASC", "AUTO_INCREMENT", "AVG", "BEGIN", "BETWEEN", "BIGINT",
    "BOOLEAN", "BY", "CASCADE", "CASE", "CAST", "CHAR", "CHECK", "COALESCE", "COLLATE", "COLUMN", "COMMIT", "CONFLICT",
    "CONSTRAINT", "COUNT", "CREATE", "CROSS", "CURRENT_DATE", "CURRENT_TIMESTAMP", "DATABASE", "DECIMAL", "DECLARE",
    "DEFAULT", "DELETE", "DESC", "DISTINCT", "DO", "DOUBLE", "DROP", "ELSE", "END", "ESCAPE", "EXCEPT", "EXEC", "EXISTS",
    "EXPLAIN", "FALSE", "FETCH", "FILTER", "FIRST", "FLOAT", "FOR", "FOREIGN", "FROM", "FULL", "FUNCTION", "GRANT", "GROUP",
    "HAVING", "IF", "ILIKE", "IN", "INDEX", "INNER", "INSERT", "INT", "INTEGER", "INTERSECT", "INTERVAL", "INTO", "IS",
    "JOIN", "KEY", "LANGUAGE", "LATERAL", "LEFT", "LIKE", "LIMIT", "MAX", "MERGE", "MIN", "MINUS", "NATURAL", "NEXT", "NOT",
    "NOTHING", "NULL", "NULLIF", "NUMERIC", "OFFSET", "ON", "ONLY", "OR", "ORDER", "OUTER", "OVER", "PARTITION", "PRECISION",
    "PRIMARY", "PROCEDURE", "REAL", "RECURSIVE", "REFERENCES", "REPLACE", "RETURN", "RETURNING", "RETURNS", "REVOKE",
    "RIGHT", "ROLLBACK", "ROW", "ROWS", "SCHEMA", "SELECT", "SERIAL", "SET", "SMALLINT", "SOME", "SUM", "TABLE", "TEMPORARY",
    "THEN", "TIMESTAMP", "TO", "TOP", "TRANSACTION", "TRIGGER", "TRUE", "TRUNCATE", "UNION", "UNIQUE", "UPDATE", "USING",
    "VALUES", "VARCHAR", "VIEW", "WHEN", "WHERE", "WINDOW", "WITH",
];

fn is_kw(w: &str) -> bool {
    KEYWORDS.iter().any(|k| k.eq_ignore_ascii_case(w))
}

/// Same tokens (white space aside); keywords may differ in case.
fn same(a: &[Tok], b: &[Tok]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| x.k == y.k && (x.text == y.text || (x.k == K::Word && x.text.eq_ignore_ascii_case(&y.text) && is_kw(&x.text))))
}

/// `a` and `b` are the same SQL for Dbnova: same tokens, and the statements it runs
/// (split on ";" and blank lines) are the same.
fn equivalent_sql(a: &str, b: &str, d: Dialect) -> bool {
    if !same(&lex_sql(a, d), &lex_sql(b, d)) {
        return false;
    }
    let (sa, sb) = (crate::db::split_sql(a), crate::db::split_sql(b));
    sa.len() == sb.len() && sa.iter().zip(&sb).all(|(x, y)| same(&lex_sql(x, d), &lex_sql(y, d)))
}

// ------------------------------------------------------------------------------------ writer

struct W {
    s: String,
    unit: String,
    /// rientro della riga corrente
    level: usize,
    /// nothing written on the current line yet
    fresh: bool,
    /// the current line keeps its indentation (statements left as written)
    raw_lead: Option<String>,
}

impl W {
    fn new(indent: usize) -> W {
        W { s: String::new(), unit: " ".repeat(indent), level: 0, fresh: true, raw_lead: None }
    }
    fn trim(&mut self) {
        while self.s.ends_with(' ') || self.s.ends_with('\t') {
            self.s.pop();
        }
    }
    fn nl(&mut self, level: usize) {
        self.trim();
        if !self.s.is_empty() && !self.fresh {
            self.s.push('\n');
        }
        self.level = level;
        self.fresh = true;
        self.raw_lead = None;
    }
    fn nl_raw(&mut self, lead: &str) {
        self.nl(0);
        self.raw_lead = Some(lead.to_string());
    }
    fn put(&mut self, text: &str, space: bool) {
        if self.fresh {
            if !self.s.is_empty() || self.level > 0 {
                match self.raw_lead.take() {
                    Some(l) => self.s.push_str(&l),
                    None => self.s.push_str(&self.unit.repeat(self.level)),
                }
            }
            self.fresh = false;
        } else if space {
            self.s.push(' ');
        }
        self.s.push_str(text);
    }
}

// --------------------------------------------------------------------------------------- SQL

const SPACED: &[&str] = &["=", "<>", "!=", "<", ">", "<=", ">="];

/// One space between two tokens on the same line? Spaces are only added after commas and around
/// comparisons, and only taken away inside brackets and before , ; — elsewhere the text keeps
/// what it had (so `x::int`, `e'…'`, `count(*)`, `a.b` stay as written).
fn sql_space(prev: Option<&Tok>, t: &Tok) -> bool {
    let Some(p) = prev else { return false };
    if p.punct("(") || p.punct("[") {
        return false;
    }
    if t.punct(")") || t.punct(",") || t.punct(";") || t.punct("]") {
        return false;
    }
    if p.punct(",") {
        return true;
    }
    if (t.k == K::Op && SPACED.contains(&t.text.as_str())) || (p.k == K::Op && SPACED.contains(&p.text.as_str())) {
        return true;
    }
    t.ws
}

#[derive(Clone, Copy, PartialEq)]
enum Cl {
    None,
    /// commas start a new line (SELECT, FROM, GROUP BY, SET, VALUES…)
    List,
    /// AND / OR start a new line (WHERE, HAVING)
    Cond,
    Other,
}

#[derive(Clone, Copy, PartialEq)]
enum Fk {
    /// a query (the statement, or a subquery in brackets)
    Query,
    /// brackets kept on one line
    Inline,
    /// the column list of CREATE TABLE
    Block,
}

struct Frame {
    k: Fk,
    base: usize,
    open_level: usize,
    clause: Cl,
    between: bool,
    case: usize,
    /// formatted as a query; else the lines stay as written
    dml: bool,
    first: bool,
}

enum Ck {
    /// the clause's content goes on the next lines, indented
    Block(Cl),
    /// a new line, the content after it
    Line(Cl),
    Join,
    SetOp,
}

fn word(toks: &[Tok], i: usize) -> String {
    toks.get(i).map(|t| t.upper()).unwrap_or_default()
}

/// The clause starting at `i`. `after_op`: the word follows an operator or a comma (then VALUES
/// is MySQL's function, as in `b = VALUES(b)`).
fn clause_at(toks: &[Tok], i: usize, first: bool, after_op: bool) -> Option<(usize, Ck)> {
    let w = |k: usize| word(toks, i + k);
    Some(match w(0).as_str() {
        "SELECT" | "FROM" | "RETURNING" | "WINDOW" => (1, Ck::Block(Cl::List)),
        "VALUES" if !after_op => (1, Ck::Block(Cl::List)),
        "WHERE" | "HAVING" => (1, Ck::Block(Cl::Cond)),
        "GROUP" | "ORDER" if w(1) == "BY" => (2, Ck::Block(Cl::List)),
        "SET" if !first => (1, Ck::Block(Cl::List)),
        "WITH" if first => (if w(1) == "RECURSIVE" { 2 } else { 1 }, Ck::Block(Cl::List)),
        "UPDATE" if first => (1, Ck::Block(Cl::List)),
        "INSERT" | "DELETE" | "REPLACE" | "MERGE" if first => (1, Ck::Line(Cl::Other)),
        "LIMIT" | "OFFSET" | "FETCH" => (1, Ck::Line(Cl::Other)),
        "UNION" => (if matches!(w(1).as_str(), "ALL" | "DISTINCT") { 2 } else { 1 }, Ck::SetOp),
        "INTERSECT" | "EXCEPT" | "MINUS" => (1, Ck::SetOp),
        "JOIN" | "STRAIGHT_JOIN" => (1, Ck::Join),
        "INNER" | "CROSS" | "NATURAL" if w(1) == "JOIN" => (2, Ck::Join),
        "CROSS" | "OUTER" if w(1) == "APPLY" => (2, Ck::Join),
        "LEFT" | "RIGHT" | "FULL" if w(1) == "JOIN" => (2, Ck::Join),
        "LEFT" | "RIGHT" | "FULL" if w(1) == "OUTER" && w(2) == "JOIN" => (3, Ck::Join),
        _ => return None,
    })
}

/// The index of the bracket closing the one at `i` (or the end).
fn closing(toks: &[Tok], i: usize) -> usize {
    let mut depth = 0i32;
    for (j, t) in toks.iter().enumerate().skip(i) {
        if t.punct("(") {
            depth += 1;
        } else if t.punct(")") {
            depth -= 1;
            if depth == 0 {
                return j;
            }
        }
    }
    toks.len().saturating_sub(1)
}

/// After SELECT: DISTINCT, ALL, DISTINCT ON (…), TOP n stay on its line. Returns how many tokens.
fn select_modifiers(toks: &[Tok], i: usize) -> usize {
    let mut j = i;
    loop {
        match word(toks, j).as_str() {
            "DISTINCT" | "ALL" => j += 1,
            "ON" if j > i && word(toks, j - 1) == "DISTINCT" && toks.get(j + 1).is_some_and(|t| t.punct("(")) => j = closing(toks, j + 1) + 1,
            "TOP" => {
                j += 1;
                if toks.get(j).is_some_and(|t| t.punct("(")) {
                    j = closing(toks, j) + 1;
                } else if j < toks.len() {
                    j += 1;
                }
                if word(toks, j) == "PERCENT" {
                    j += 1;
                }
                if word(toks, j) == "WITH" && word(toks, j + 1) == "TIES" {
                    j += 2;
                }
            }
            _ => break,
        }
    }
    j.min(toks.len()) - i
}

/// Words whose case never changes: names after FROM / JOIN / INTO / UPDATE / TABLE (on MySQL
/// table names may be case sensitive) and parts of qualified names (a.b).
fn cased(toks: &[Tok], i: usize, o: &Options) -> String {
    let t = &toks[i];
    if t.k != K::Word || o.case == KwCase::Keep || !is_kw(&t.text) {
        return t.text.clone();
    }
    let prev = toks[..i].iter().rev().find(|x| !x.comment());
    if prev.is_some_and(|p| p.punct(".")) || toks.get(i + 1).is_some_and(|n| n.punct(".")) {
        return t.text.clone();
    }
    let up = t.upper();
    if let Some(p) = prev {
        if matches!(p.upper().as_str(), "FROM" | "JOIN" | "INTO" | "UPDATE" | "TABLE") && !matches!(up.as_str(), "IF" | "NOT" | "EXISTS" | "ONLY" | "LATERAL" | "SELECT") {
            return t.text.clone();
        }
    }
    if o.case == KwCase::Upper { up } else { t.text.to_ascii_lowercase() }
}

fn fmt_stmt(toks: &[Tok], o: &Options) -> String {
    let mut w = W::new(o.indent);
    let words: Vec<String> = toks.iter().filter(|t| t.k == K::Word).map(|t| t.upper()).collect();
    let w0 = words.first().cloned().unwrap_or_default();
    let dml0 = matches!(w0.as_str(), "SELECT" | "WITH" | "INSERT" | "UPDATE" | "DELETE" | "REPLACE" | "MERGE" | "VALUES" | "EXPLAIN");
    // CREATE … TABLE name ( columns ): the columns one per line
    let first_paren = toks.iter().position(|t| t.punct("(")).unwrap_or(toks.len());
    let create_table = w0 == "CREATE" && toks[..first_paren].iter().any(|t| t.upper() == "TABLE") && !toks[..first_paren].iter().any(|t| t.upper() == "AS");
    let mut frames = vec![Frame { k: Fk::Query, base: 0, open_level: 0, clause: Cl::None, between: false, case: 0, dml: dml0, first: true }];
    let mut pending: Option<usize> = None;
    let mut hold = 0usize;
    let mut prev: Option<usize> = None;
    let mut i = 0;
    while i < toks.len() {
        let t = &toks[i];
        let fi = frames.len() - 1;
        // the frame that decides the layout: the nearest one that isn't a bracket on one line
        let qi = frames.iter().rposition(|f| f.k != Fk::Inline).unwrap_or(0);
        let raw = frames[qi].k == Fk::Query && !frames[qi].dml;
        if raw && t.nl > 0 && !w.s.is_empty() {
            pending = None;
            w.nl_raw(&t.lead);
        }
        if t.comment() {
            if t.nl > 0 && !w.s.is_empty() && !raw {
                let l = pending.take().unwrap_or(w.level);
                w.nl(l);
            }
            w.put(&t.text, true);
            if t.k == K::LineComment {
                pending = Some(pending.unwrap_or(w.level));
            } else if !raw && pending.is_none() && toks.get(i + 1).is_some_and(|n| n.nl > 0) {
                pending = Some(w.level);
            }
            i += 1;
            continue;
        }
        let up = t.upper();
        let qualified = prev.is_some_and(|p| toks[p].punct(".")) || toks.get(i + 1).is_some_and(|n| n.punct("."));
        // CREATE VIEW … AS SELECT: from here on, a query
        if raw && fi == 0 && matches!(up.as_str(), "SELECT" | "WITH") && prev.is_some_and(|p| toks[p].upper() == "AS") {
            frames[0].dml = true;
            frames[0].first = true;
        }
        let f = &frames[qi];
        let layout = fi == qi && f.k == Fk::Query && f.dml && f.case == 0 && !qualified;
        if layout && t.k == K::Word {
            let after_op = prev.is_some_and(|p| toks[p].k == K::Op || toks[p].punct(","));
            if let Some((nw, ck)) = clause_at(toks, i, f.first, after_op) {
                let base = f.base;
                pending = None;
                hold = 0;
                match ck {
                    Ck::Block(_) | Ck::Line(_) | Ck::SetOp => w.nl(base),
                    Ck::Join => w.nl(base + 1),
                }
                for k in 0..nw {
                    w.put(&cased(toks, i + k, o), k > 0 || !w.fresh);
                }
                let f = &mut frames[qi];
                f.first = false;
                f.between = false;
                match ck {
                    Ck::Block(cl) => {
                        f.clause = cl;
                        pending = Some(base + 1);
                        if up == "SELECT" {
                            hold = select_modifiers(toks, i + nw);
                        }
                    }
                    Ck::Line(cl) => f.clause = cl,
                    Ck::Join => f.clause = Cl::List,
                    Ck::SetOp => {
                        f.clause = Cl::None;
                        pending = Some(base);
                    }
                }
                prev = Some(i + nw - 1);
                i += nw;
                continue;
            }
            if (up == "AND" || up == "OR") && f.clause == Cl::Cond {
                if f.between && up == "AND" {
                    frames[qi].between = false;
                } else {
                    let base = f.base;
                    pending = None;
                    hold = 0;
                    w.nl(base + 1);
                    w.put(&cased(toks, i, o), false);
                    prev = Some(i);
                    i += 1;
                    continue;
                }
            }
        }
        // the new line waiting after a clause (or a comma), unless SELECT's DISTINCT / TOP come first
        if hold > 0 {
            hold -= 1;
        } else if let Some(l) = pending.take() {
            w.nl(l);
        }
        let ptok = prev.map(|p| &toks[p]);
        if t.k == K::Word && !qualified {
            let f = &mut frames[fi];
            match up.as_str() {
                "BETWEEN" => f.between = true,
                "CASE" => f.case += 1,
                "END" if f.case > 0 => f.case -= 1,
                _ => {}
            }
        }
        if t.punct("(") {
            let sub = toks[i + 1..].iter().find(|x| !x.comment()).is_some_and(|n| matches!(n.upper().as_str(), "SELECT" | "WITH"));
            w.put("(", sql_space(ptok, t));
            let lvl = w.level;
            if sub {
                frames.push(Frame { k: Fk::Query, base: lvl + 1, open_level: lvl, clause: Cl::None, between: false, case: 0, dml: true, first: true });
            } else if create_table && i == first_paren {
                frames.push(Frame { k: Fk::Block, base: lvl + 1, open_level: lvl, clause: Cl::List, between: false, case: 0, dml: false, first: true });
                pending = Some(lvl + 1);
            } else {
                frames.push(Frame { k: Fk::Inline, base: lvl, open_level: lvl, clause: Cl::None, between: false, case: 0, dml: false, first: true });
            }
        } else if t.punct(")") {
            if frames.len() > 1 {
                let f = frames.pop().unwrap_or_else(|| unreachable!());
                if f.k != Fk::Inline {
                    pending = None;
                    w.nl(f.open_level);
                }
            }
            w.put(")", sql_space(ptok, t));
        } else if t.punct(",") {
            w.put(",", false);
            let f = &frames[fi];
            if f.k == Fk::Block {
                pending = Some(f.base);
            } else if f.k == Fk::Query && f.dml && f.case == 0 && f.clause == Cl::List {
                pending = Some(f.base + 1);
            }
        } else {
            w.put(&cased(toks, i, o), sql_space(ptok, t));
        }
        // (after ")" the frame is gone: its parent already had the "(")
        if let Some(f) = frames.get_mut(fi) {
            f.first = false;
        }
        prev = Some(i);
        i += 1;
    }
    w.trim();
    w.s
}

/// Formats SQL: statements (separated by ";" or a blank line) one by one, a blank line between
/// them. Err when the result wouldn't be the same SQL.
pub fn format_sql(text: &str, d: Dialect, o: &Options) -> Result<String, String> {
    let toks = lex_sql(text, d);
    if toks.is_empty() {
        return Ok(text.to_string());
    }
    let mut stmts: Vec<Vec<Tok>> = vec![Vec::new()];
    for t in toks {
        let cur = stmts.last_mut().unwrap_or_else(|| unreachable!());
        if !cur.is_empty() && t.nl >= 2 {
            stmts.push(vec![t]);
            continue;
        }
        let semi = t.punct(";");
        cur.push(t);
        if semi {
            stmts.push(Vec::new());
        }
    }
    stmts.retain(|s| !s.is_empty());
    let mut body = String::new();
    for (k, s) in stmts.iter().enumerate() {
        if k > 0 {
            // a comment after ";" on the same line stays there
            if s[0].comment() && s[0].nl == 0 {
                body.push(' ');
            } else {
                body.push_str("\n\n");
            }
        }
        body.push_str(&fmt_stmt(s, o));
    }
    let pre = &text[..text.len() - text.trim_start().len()];
    let post = &text[text.trim_end().len()..];
    let out = format!("{pre}{body}{post}");
    if equivalent_sql(text, &out, d) { Ok(out) } else { Err(CHANGED.into()) }
}

// ----------------------------------------------------------------------------------- MongoDB

fn lex_js(src: &str) -> Vec<Tok> {
    let c: Vec<char> = src.chars().collect();
    let n = c.len();
    let at = |i: usize| c.get(i).copied().unwrap_or('\0');
    let mut out: Vec<Tok> = Vec::new();
    let (mut nl, mut ws, mut lead) = (0usize, false, String::new());
    let mut i = 0;
    while i < n {
        let ch = c[i];
        if ch.is_whitespace() {
            ws = true;
            if ch == '\n' {
                nl += 1;
                lead.clear();
            } else if ch != '\r' {
                lead.push(ch);
            }
            i += 1;
            continue;
        }
        let start = i;
        let last = out.last();
        // a "/" where a value starts is a regular expression
        let value_pos = last.is_none_or(|t| t.k == K::Op || ["(", ",", ":", "[", "{", ";"].iter().any(|p| t.punct(p)));
        let k;
        if ch == '/' && at(i + 1) == '/' {
            i = line_end(&c, i);
            k = K::LineComment;
        } else if ch == '/' && at(i + 1) == '*' {
            i = block_end(&c, i);
            k = K::BlockComment;
        } else if ch == '"' || ch == '\'' || ch == '`' {
            i = end_quote(&c, i + 1, ch, true);
            k = K::Str;
        } else if ch == '/' && value_pos {
            let mut j = i + 1;
            let mut class = false;
            while j < n && c[j] != '\n' {
                match c[j] {
                    '\\' => j += 1,
                    '[' => class = true,
                    ']' => class = false,
                    '/' if !class => break,
                    _ => {}
                }
                j += 1;
            }
            j = (j + 1).min(n);
            while j < n && c[j].is_alphabetic() {
                j += 1;
            }
            i = j;
            k = K::Str;
        } else if ch.is_ascii_digit() || (ch == '.' && at(i + 1).is_ascii_digit() && last.is_none_or(|t| t.k != K::Word && !t.punct(")") && !t.punct("]"))) {
            i = number_end(&c, i + 1);
            k = K::Num;
        } else if is_ident(ch) {
            while i < n && is_ident(c[i]) {
                i += 1;
            }
            k = K::Word;
        } else if "{}[](),:;.".contains(ch) {
            i += 1;
            k = K::Punct;
        } else {
            i += 1;
            while i < n && "+-*<>=!&|?%^~".contains(c[i]) {
                i += 1;
            }
            k = K::Op;
        }
        out.push(Tok { k, text: c[start..i].iter().collect(), nl, ws: ws || out.is_empty(), lead: std::mem::take(&mut lead) });
        nl = 0;
        ws = false;
    }
    out
}

enum Node {
    T(usize),
    /// (open, children, close)
    G(usize, Vec<Node>, usize),
}

fn tree(toks: &[Tok]) -> Result<Vec<Node>, String> {
    let mut stack: Vec<(usize, Vec<Node>)> = vec![(usize::MAX, Vec::new())];
    for (i, t) in toks.iter().enumerate() {
        if t.k != K::Punct {
            stack.last_mut().unwrap_or_else(|| unreachable!()).1.push(Node::T(i));
            continue;
        }
        match t.text.as_str() {
            "(" | "[" | "{" => stack.push((i, Vec::new())),
            ")" | "]" | "}" => {
                if stack.len() < 2 {
                    return Err(UNBALANCED.into());
                }
                let (open, kids) = stack.pop().unwrap_or_else(|| unreachable!());
                let pair = match toks[open].text.as_str() {
                    "(" => ")",
                    "[" => "]",
                    _ => "}",
                };
                if t.text != pair {
                    return Err(UNBALANCED.into());
                }
                stack.last_mut().unwrap_or_else(|| unreachable!()).1.push(Node::G(open, kids, i));
            }
            _ => stack.last_mut().unwrap_or_else(|| unreachable!()).1.push(Node::T(i)),
        }
    }
    if stack.len() != 1 {
        return Err(UNBALANCED.into());
    }
    Ok(stack.pop().map(|s| s.1).unwrap_or_default())
}

fn js_space(prev: Option<&Tok>, t: &Tok) -> bool {
    let Some(p) = prev else { return false };
    if p.punct("{") {
        return !t.punct("}");
    }
    if p.punct("(") || p.punct("[") || p.punct(".") {
        return false;
    }
    if t.punct(")") || t.punct("]") || t.punct(",") || t.punct(":") || t.punct(";") || t.punct(".") {
        return false;
    }
    if t.punct("}") || p.punct(",") || p.punct(":") {
        return true;
    }
    t.ws
}

/// Objects and arrays shorter than this stay on one line.
const JS_INLINE: usize = 70;

struct Js<'a> {
    toks: &'a [Tok],
    w: W,
    last: Option<usize>,
}

impl Js<'_> {
    fn first(n: &Node) -> usize {
        match n {
            Node::T(i) | Node::G(i, _, _) => *i,
        }
    }

    fn tok(&mut self, i: usize) {
        let t = &self.toks[i];
        let sp = js_space(self.last.map(|l| &self.toks[l]), t);
        self.w.put(&t.text, sp);
        self.last = Some(i);
        if t.k == K::LineComment {
            let l = self.w.level;
            self.w.nl(l);
        }
    }

    /// The group on one line, or None (too long, or a comment inside).
    fn flat(&self, nodes: &[Node], prev: Option<usize>, out: &mut String) -> Option<Option<usize>> {
        let mut last = prev;
        for n in nodes {
            match n {
                Node::T(i) => {
                    let t = &self.toks[*i];
                    if t.comment() {
                        return None;
                    }
                    if !out.is_empty() && js_space(last.map(|l| &self.toks[l]), t) {
                        out.push(' ');
                    }
                    out.push_str(&t.text);
                    last = Some(*i);
                }
                Node::G(o, kids, c) => {
                    if !out.is_empty() && js_space(last.map(|l| &self.toks[l]), &self.toks[*o]) {
                        out.push(' ');
                    }
                    out.push_str(&self.toks[*o].text);
                    last = self.flat(kids, Some(*o), out)?;
                    if js_space(last.map(|l| &self.toks[l]), &self.toks[*c]) {
                        out.push(' ');
                    }
                    out.push_str(&self.toks[*c].text);
                    last = Some(*c);
                }
            }
            if out.len() > JS_INLINE {
                return None;
            }
        }
        Some(last)
    }

    fn seq(&mut self, nodes: &[Node], top: bool) {
        for n in nodes {
            let i = Self::first(n);
            if top && self.toks[i].nl > 0 && !self.w.s.is_empty() {
                // at the top the lines stay: Dbnova reads a new line as a new command
                if self.toks[i].nl > 1 {
                    self.w.nl(0);
                    self.w.s.push('\n');
                }
                self.w.nl(if self.toks[i].punct(".") { 1 } else { 0 });
            } else if top && self.last.is_some_and(|l| self.toks[l].punct(";")) {
                self.w.nl(0);
            }
            match n {
                Node::T(i) => self.tok(*i),
                Node::G(o, kids, c) => self.group(*o, kids, *c),
            }
        }
    }

    fn group(&mut self, o: usize, kids: &[Node], c: usize) {
        let open = &self.toks[o];
        if open.punct("(") {
            self.tok(o);
            self.seq(kids, false);
            self.tok(c);
            return;
        }
        let mut s = String::new();
        if self.flat(kids, Some(o), &mut s).is_some() && s.len() + self.w.s.len() - self.w.s.rfind('\n').map(|x| x + 1).unwrap_or(0) < 100 {
            self.tok(o);
            for k in kids {
                match k {
                    Node::T(i) => self.tok(*i),
                    Node::G(a, kk, b) => self.group(*a, kk, *b),
                }
            }
            self.tok(c);
            return;
        }
        // one item per line
        let level = self.w.level;
        self.tok(o);
        let mut items: Vec<(&[Node], Option<usize>)> = Vec::new();
        let mut from = 0;
        for (k, n) in kids.iter().enumerate() {
            if let Node::T(i) = n {
                if self.toks[*i].punct(",") {
                    items.push((&kids[from..k], Some(*i)));
                    from = k + 1;
                }
            }
        }
        items.push((&kids[from..], None));
        for (item, comma) in items {
            let mut item = item;
            // a comment after the comma on the same line stays after it
            if let Some(Node::T(i)) = item.first() {
                if self.toks[*i].comment() && self.toks[*i].nl == 0 && self.last.is_some_and(|l| self.toks[l].punct(",")) {
                    self.tok(*i);
                    item = &item[1..];
                }
            }
            if !item.is_empty() {
                self.w.nl(level + 1);
                self.seq(item, false);
            }
            if let Some(cm) = comma {
                self.tok(cm);
            }
        }
        self.w.nl(level);
        self.tok(c);
    }
}

/// Formats MongoDB commands (or a JSON document): objects and arrays one field per line when
/// they don't fit on a short line. Err when the brackets don't match or the result would differ.
pub fn format_mongo(text: &str, indent: usize) -> Result<String, String> {
    let toks = lex_js(text);
    if toks.is_empty() {
        return Ok(text.to_string());
    }
    let nodes = tree(&toks)?;
    let mut js = Js { toks: &toks, w: W::new(indent), last: None };
    js.seq(&nodes, true);
    js.w.trim();
    let pre = &text[..text.len() - text.trim_start().len()];
    let post = &text[text.trim_end().len()..];
    let out = format!("{pre}{}{post}", js.w.s);
    if equivalent_mongo(text, &out) { Ok(out) } else { Err(CHANGED.into()) }
}

fn same_exact(a: &[Tok], b: &[Tok]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.k == y.k && x.text == y.text)
}

fn equivalent_mongo(a: &str, b: &str) -> bool {
    if !same_exact(&lex_js(a), &lex_js(b)) {
        return false;
    }
    let (sa, sb) = (crate::db::shell::split_statements(a), crate::db::shell::split_statements(b));
    sa.len() == sb.len() && sa.iter().zip(&sb).all(|(x, y)| same_exact(&lex_js(x), &lex_js(y)))
}

/// Editor SQL > Formatta for a tab of this kind of connection (None: generic SQL).
pub fn format_for(text: &str, kind: Option<DriverKind>, o: &Options) -> Result<String, String> {
    match kind {
        Some(DriverKind::MongoDb) => format_mongo(text, o.indent),
        Some(k) => format_sql(text, Dialect::of(k), o),
        None => format_sql(text, Dialect::Generic, o),
    }
}

/// Where `pos` (a character index in `old`) ends up in `new`: after the same number of
/// characters that aren't white space.
pub fn map_pos(old: &str, new: &str, pos: usize) -> usize {
    let n = old.chars().take(pos).filter(|c| !c.is_whitespace()).count();
    if n == 0 {
        return new.chars().take_while(|c| c.is_whitespace()).count().min(pos);
    }
    let mut seen = 0;
    for (i, c) in new.chars().enumerate() {
        if !c.is_whitespace() {
            seen += 1;
            if seen == n {
                return i + 1;
            }
        }
    }
    new.chars().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    const UP2: Options = Options { case: KwCase::Upper, indent: 2 };

    fn f(sql: &str, d: Dialect) -> String {
        format_sql(sql, d, &UP2).unwrap_or_else(|e| panic!("{e}\n{sql}"))
    }

    /// The words and symbols before and after (white space aside, keywords in any case).
    fn words(sql: &str, d: Dialect) -> Vec<String> {
        lex_sql(sql, d).iter().map(|t| if t.k == K::Word && is_kw(&t.text) { t.text.to_uppercase() } else { t.text.clone() }).collect()
    }

    /// Queries of every dialect, including the ones a generic formatter gets wrong.
    fn corpus() -> Vec<(Dialect, &'static str)> {
        vec![
            (Dialect::SqlServer, "select [Order Details].[Unit Price], [Customer Name] from [dbo].[Order Details] where [Unit Price] > 10"),
            (Dialect::SqlServer, "select top 10 [order], [status] from [Sales Orders] with (nolock) where [ship date] >= '2024-01-01' order by [order] desc"),
            (Dialect::SqlServer, "select top (5) percent * from t; select @@rowcount, @x, #tmp.a from #tmp"),
            (Dialect::SqlServer, "select N'caffè', [a]]b] from t"),
            (Dialect::Postgres, "create function f() returns int as $$ select   1;  select 2 $$ language sql"),
            (Dialect::Postgres, "create function g(a int) returns setof t as $fn$\n  SELECT * FROM t WHERE x = a;\n  -- dentro\n$fn$ language sql"),
            (Dialect::Postgres, "select e'\\n', E'it\\'s', x::int, a->>'k', '{1,2}'::int[] from t where data @> '{\"a\":1}'"),
            (Dialect::Postgres, "select \"status\", \"name\", \"type\", \"order\" from \"Order Items\" where \"status\" = 'open'"),
            (Dialect::Postgres, "select $1, b from t where c = $2 and d = any($3)"),
            (Dialect::MySql, "select `status`, `name`, `type`, `order` from `order items` where `status` = 'it\\'s' # commento\nand `type` in (1,2)"),
            (Dialect::MySql, "select \"stringa\", 'a\\\\' from t where a=@x and b<=>c and j->>'$.k' = 1"),
            (Dialect::MySql, "insert into t (a,b) values (1,'x'),(2,'y') on duplicate key update b=values(b)"),
            (Dialect::Sqlite, "select a, case when b > 1 then case when c then 'x' else 'y' end else 'z' end as k from t"),
            (Dialect::Generic, "select * from a where id in (select a_id from b where b.x in (select x from c)) and exists (select 1 from d)"),
            (Dialect::Generic, "with x as (select 1 as a), y as (select a from x) select * from x join y on x.a = y.a"),
            (Dialect::Generic, "with recursive r(n) as (select 1 union all select n+1 from r where n < 5) select n from r"),
            (Dialect::Generic, "select a, -- prima colonna\n b /* seconda */, c -- terza\nfrom t -- tabella\nwhere a = 1 -- condizione\n  and b between 1 and 2 or c is not null"),
            (Dialect::Generic, "select count(*), sum(x) filter (where y > 0) over (partition by z order by w) from t group by z having count(*) > 1 order by 1 limit 10 offset 5"),
            (Dialect::Generic, "update t set a = 1, b = (select max(b) from u) where id = 3"),
            (Dialect::Generic, "delete from t where a = 'x;y' and b = \"q;r\""),
            (Dialect::Generic, "select a from t1 left outer join t2 on t1.id = t2.id inner join t3 using (id) cross join t4"),
            (Dialect::Generic, "create table t (id integer primary key, name varchar(10) not null, price numeric(10,2) default 0, unique (name))"),
            (Dialect::Generic, "select 1;\nselect 2; -- dopo\nselect 3\n\nselect 4"),
            (Dialect::Generic, "create view v as select a, b from t where c"),
            (Dialect::Generic, "select a from t union select b from u except select c from w"),
            (Dialect::Postgres, "create index i on t (a, b);\nalter table t add column c int;\ngrant select, update on t to bob"),
            (Dialect::Generic, "select 'it''s', '', a.\"b c\", .5, 1e-3 from t"),
        ]
    }

    #[test]
    fn the_words_and_symbols_never_change() {
        for (d, q) in corpus() {
            for case in [KwCase::Upper, KwCase::Lower, KwCase::Keep] {
                for indent in [2, 4] {
                    let o = Options { case, indent };
                    let out = format_sql(q, d, &o).unwrap_or_else(|e| panic!("{e}\n{q}"));
                    assert_eq!(words(q, d), words(&out, d), "\n{q}\n---\n{out}");
                    // formatting again changes nothing
                    assert_eq!(format_sql(&out, d, &o).unwrap(), out, "\n{q}");
                    // Dbnova runs the same statements
                    assert_eq!(crate::db::split_sql(q).len(), crate::db::split_sql(&out).len(), "\n{q}\n---\n{out}");
                }
            }
        }
    }

    #[test]
    fn sql_server_brackets_stay_whole() {
        let out = f("select [Order Details].[Unit Price] from [dbo].[Order Details]", Dialect::SqlServer);
        assert_eq!(out, "SELECT\n  [Order Details].[Unit Price]\nFROM\n  [dbo].[Order Details]");
        // what a generic formatter produced is refused
        assert!(!equivalent_sql("select [Order Details] from t", "SELECT [ Order Details ] FROM t", Dialect::SqlServer));
    }

    #[test]
    fn postgres_dollar_strings_and_escapes_stay() {
        let q = "create function f() returns int as $$ select   1;  select 2 $$ language sql";
        let out = f(q, Dialect::Postgres);
        assert!(out.contains("$$ select   1;  select 2 $$"), "{out}");
        let q = "create function g() returns int as $body$\nselect   1;\n\nselect 2\n$body$ language sql";
        let out = f(q, Dialect::Postgres);
        assert!(out.contains("$body$\nselect   1;\n\nselect 2\n$body$"), "{out}");
        let out = f("select e'\\n', E'it\\'s', x::int from t", Dialect::Postgres);
        assert_eq!(out, "SELECT\n  e'\\n',\n  E'it\\'s',\n  x::INT\nFROM\n  t");
        assert!(!equivalent_sql("select e'\\n'", "SELECT e '\\n'", Dialect::Postgres));
    }

    #[test]
    fn quoted_names_keep_their_case_keywords_change() {
        let out = f("select \"status\", `name`, status, name from \"order\"", Dialect::Postgres);
        assert!(out.contains("\"status\"") && out.contains("\"order\""), "{out}");
        let out = f("select `status`, `type`, `order` from `order`", Dialect::MySql);
        assert_eq!(out, "SELECT\n  `status`,\n  `type`,\n  `order`\nFROM\n  `order`");
        // a table name after FROM keeps its case (MySQL table names may be case sensitive)
        let out = f("select a from user join Status on 1=1", Dialect::MySql);
        assert!(out.contains("FROM\n  user") && out.contains("JOIN Status ON 1 = 1"), "{out}");
        let o = Options { case: KwCase::Lower, indent: 4 };
        assert_eq!(format_sql("SELECT A FROM T WHERE B", Dialect::Generic, &o).unwrap(), "select\n    A\nfrom\n    T\nwhere\n    B");
        let o = Options { case: KwCase::Keep, indent: 2 };
        assert_eq!(format_sql("Select a From t", Dialect::Generic, &o).unwrap(), "Select\n  a\nFrom\n  t");
        // an identifier changing case is a different query
        assert!(!equivalent_sql("select Name from t", "select name from t", Dialect::MySql));
        assert!(equivalent_sql("select name from t", "SELECT name FROM t", Dialect::MySql));
    }

    #[test]
    fn subqueries_ctes_and_cases() {
        let out = f("select a from t where id in (select id from u where x = 1) and y = 2", Dialect::Generic);
        assert_eq!(out, "SELECT\n  a\nFROM\n  t\nWHERE\n  id IN (\n    SELECT\n      id\n    FROM\n      u\n    WHERE\n      x = 1\n  )\n  AND y = 2");
        let out = f("with x as (select 1 as a) select a from x", Dialect::Generic);
        assert_eq!(out, "WITH\n  x AS (\n    SELECT\n      1 AS a\n  )\nSELECT\n  a\nFROM\n  x");
        let out = f("select case when a then case when b then 1 else 2 end else 3 end, c from t where a between 1 and 2 and b", Dialect::Generic);
        assert_eq!(out, "SELECT\n  CASE WHEN a THEN CASE WHEN b THEN 1 ELSE 2 END ELSE 3 END,\n  c\nFROM\n  t\nWHERE\n  a BETWEEN 1 AND 2\n  AND b");
    }

    #[test]
    fn comments_at_line_end_stay_there() {
        let out = f("select a, -- prima\n b from t -- tabella\nwhere a = 1 -- uno\nand b = 2", Dialect::Generic);
        assert_eq!(out, "SELECT\n  a, -- prima\n  b\nFROM\n  t -- tabella\nWHERE\n  a = 1 -- uno\n  AND b = 2");
        let out = f("select 1; -- dopo\nselect 2", Dialect::Generic);
        assert_eq!(out, "SELECT\n  1; -- dopo\nSELECT\n  2");
    }

    #[test]
    fn statements_one_by_one() {
        let out = f("select 1;select 2;\n\n\nupdate t set a=1", Dialect::Generic);
        assert_eq!(out, "SELECT\n  1;\n\nSELECT\n  2;\n\nUPDATE\n  t\nSET\n  a = 1");
        // a blank line already separates statements: it stays a separation
        let out = f("select 1\n\nselect 2", Dialect::Generic);
        assert_eq!(crate::db::split_sql(&out).len(), 2);
        let out = f("create table t (id int primary key, n varchar(10))", Dialect::Generic);
        assert_eq!(out, "CREATE TABLE t (\n  id INT PRIMARY KEY,\n  n VARCHAR(10)\n)");
        let out = f("insert into t (a, b) values (1, 2), (3, 4)", Dialect::Generic);
        assert_eq!(out, "INSERT INTO t (a, b)\nVALUES\n  (1, 2),\n  (3, 4)");
        // leading and trailing white space of a selection stay
        assert_eq!(f("  select 1\n", Dialect::Generic), "  SELECT\n  1\n");
    }

    #[test]
    fn a_meaning_change_is_refused() {
        // same words, but one statement became two for Dbnova (a blank line)
        assert!(!equivalent_sql("select 1\nfrom t", "select 1\n\nfrom t", Dialect::Generic));
        // a line comment that swallows the rest
        assert!(!equivalent_sql("select 1 -- c\nfrom t", "select 1 -- c from t", Dialect::Generic));
        // MySQL: "#" starts a comment, \' stays inside the string
        assert!(!equivalent_sql("select 'a\\'b' from t", "select 'a\\' b' from t", Dialect::MySql));
    }

    #[test]
    fn mongo_commands_and_documents() {
        let q = "db.users.find({name:'x',age:{$gt:1}}).sort({age:-1}).limit(5)";
        assert_eq!(format_mongo(q, 2).unwrap(), "db.users.find({ name: 'x', age: { $gt: 1 } }).sort({ age: -1 }).limit(5)");
        let q = "db.orders.aggregate([{$match:{status:'A',total:{$gte:100}}},{$group:{_id:'$cust',sum:{$sum:'$total'}}},{$sort:{sum:-1}}])";
        let out = format_mongo(q, 2).unwrap();
        assert_eq!(
            out,
            "db.orders.aggregate([\n  { $match: { status: 'A', total: { $gte: 100 } } },\n  { $group: { _id: '$cust', sum: { $sum: '$total' } } },\n  { $sort: { sum: -1 } }\n])"
        );
        assert_eq!(format_mongo(&out, 2).unwrap(), out);
        // statements on their own lines, a chain continued on the next line, comments, regex
        let q = "use shop\ndb.a.find({n: /a,b\\/c/i, id: ObjectId(\"65a\")}) // cerca\n  .limit(2)\n\nshow collections";
        let out = format_mongo(q, 4).unwrap();
        assert_eq!(out, "use shop\ndb.a.find({ n: /a,b\\/c/i, id: ObjectId(\"65a\") }) // cerca\n    .limit(2)\n\nshow collections");
        assert_eq!(crate::db::shell::split_statements(&out).len(), 3);
        // a JSON document
        let doc = "{\"_id\": {\"$oid\": \"65a\"}, \"nome\": \"Anna\", \"tags\": [\"a\", \"b\"], \"indirizzo\": {\"via\": \"Roma 1\", \"citta\": \"Milano\", \"cap\": \"20100\", \"note\": \"secondo piano\"}}";
        let out = format_mongo(doc, 2).unwrap();
        assert!(out.starts_with("{\n  \"_id\": { \"$oid\": \"65a\" },\n  \"nome\": \"Anna\","), "{out}");
        let v1: serde_json::Value = serde_json::from_str(doc).unwrap();
        let v2: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v1, v2);
        let q = "db.a.updateMany({ a: 1, // filtro\n b: 2 }, { $set: { c: 3 } })";
        let out = format_mongo(q, 2).unwrap();
        assert_eq!(out, "db.a.updateMany({\n  a: 1, // filtro\n  b: 2\n}, { $set: { c: 3 } })");
        assert_eq!(format_mongo("db.a.find({a: 1)", 2), Err(UNBALANCED.to_string()));
    }

    #[test]
    fn cursor_follows_the_text() {
        let old = "select a from t";
        let new = "SELECT\n  a\nFROM\n  t";
        assert_eq!(map_pos(old, new, 8), 10); // after "a"
        assert_eq!(map_pos(old, new, 0), 0);
    }
}
