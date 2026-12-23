//! A small reader for mongo-shell style commands:
//! `show dbs`, `show collections`, `use x`, `db.version()`, `db.stats()`, `db.runCommand({...})`,
//! `db.coll.find({...}).sort({...}).limit(10)`, `db.getCollection("a.b").insertOne({...})`...
//! Arguments are JavaScript-ish objects (unquoted keys, single quotes, ObjectId("..."),
//! ISODate("..."), NumberLong(..), /regex/i) turned into MongoDB extended JSON.

use serde_json::Value;

#[derive(Debug, Clone)]
pub enum ShellCmd {
    ShowDbs,
    ShowCollections,
    Use(String),
    Version,
    Stats,
    CollectionNames,
    RunCommand { admin: bool, cmd: Value },
    Coll { name: String, calls: Vec<(String, Vec<Value>)> },
}

/// Splits a script into statements: ";" at top level, or a line break when all brackets are
/// closed and the next line doesn't continue the chain with ".".
pub fn split_statements(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth: i32 = 0;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '"' || c == '\'' {
            cur.push(c);
            i += 1;
            while i < chars.len() {
                cur.push(chars[i]);
                if chars[i] == '\\' && i + 1 < chars.len() {
                    cur.push(chars[i + 1]);
                    i += 2;
                    continue;
                }
                if chars[i] == c {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        match c {
            '(' | '{' | '[' => depth += 1,
            ')' | '}' | ']' => depth -= 1,
            _ => {}
        }
        if depth <= 0 && c == ';' {
            push_stmt(&mut out, &mut cur);
            i += 1;
            continue;
        }
        if depth <= 0 && c == '\n' {
            let rest: String = chars[i + 1..].iter().collect();
            if !rest.trim_start().starts_with('.') {
                push_stmt(&mut out, &mut cur);
                i += 1;
                continue;
            }
        }
        cur.push(c);
        i += 1;
    }
    push_stmt(&mut out, &mut cur);
    out
}

fn push_stmt(out: &mut Vec<String>, cur: &mut String) {
    let t = cur.trim();
    if !t.is_empty() {
        out.push(t.to_string());
    }
    cur.clear();
}

pub fn parse(text: &str) -> Result<ShellCmd, String> {
    let t = text.trim().trim_end_matches(';').trim();
    let lower = t.to_lowercase();
    let words: Vec<&str> = lower.split_whitespace().collect();
    match words.as_slice() {
        ["show", "dbs"] | ["show", "databases"] => return Ok(ShellCmd::ShowDbs),
        ["show", "collections"] | ["show", "tables"] => return Ok(ShellCmd::ShowCollections),
        ["use", _] => return Ok(ShellCmd::Use(t.split_whitespace().nth(1).unwrap_or("").to_string())),
        _ => {}
    }
    let rest = t.strip_prefix("db").ok_or_else(|| {
        t!("Comando non riconosciuto. Esempi: show dbs · show collections · use nome · db.raccolta.find({})").to_string()
    })?;
    let chars: Vec<char> = rest.chars().collect();
    let mut i = 0;
    // collection reference
    let mut coll: Option<String> = None;
    if chars.first() == Some(&'[') {
        let end = find_close(&chars, 0)?;
        let inner: String = chars[1..end].iter().collect();
        coll = Some(unquote(inner.trim())?);
        i = end + 1;
    } else if chars.first() == Some(&'.') {
        i = 1;
        let start = i;
        while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '$' || chars[i] == '-') {
            i += 1;
        }
        let name: String = chars[start..i].iter().collect();
        if i < chars.len() && chars[i] == '(' {
            // db-level function
            let end = find_close(&chars, i)?;
            let args = parse_args(&chars[i + 1..end].iter().collect::<String>())?;
            let after: String = chars[end + 1..].iter().collect();
            if !after.trim().is_empty() && name != "getCollection" && name != "getSiblingDB" {
                return Err(tf!("Testo inatteso dopo {nome}(): {testo}", nome = name, testo = after));
            }
            match name.as_str() {
                "version" => return Ok(ShellCmd::Version),
                "stats" => return Ok(ShellCmd::Stats),
                "getCollectionNames" => return Ok(ShellCmd::CollectionNames),
                "runCommand" => return Ok(ShellCmd::RunCommand { admin: false, cmd: args.into_iter().next().unwrap_or(Value::Null) }),
                "adminCommand" => return Ok(ShellCmd::RunCommand { admin: true, cmd: args.into_iter().next().unwrap_or(Value::Null) }),
                "createCollection" => {
                    let n = args.first().and_then(|v| v.as_str()).ok_or(t!("createCollection vuole un nome"))?;
                    return Ok(ShellCmd::RunCommand { admin: false, cmd: serde_json::json!({ "create": n }) });
                }
                "dropDatabase" => return Ok(ShellCmd::RunCommand { admin: false, cmd: serde_json::json!({ "dropDatabase": 1 }) }),
                "getCollection" => {
                    coll = Some(args.first().and_then(|v| v.as_str()).ok_or(t!("getCollection vuole un nome"))?.to_string());
                    i = end + 1;
                }
                other => return Err(tf!("Funzione db.{nome}() non supportata", nome = other)),
            }
        } else {
            coll = Some(name);
        }
    }
    let name = coll.ok_or(t!("Manca il nome della raccolta"))?;
    let mut calls = Vec::new();
    while i < chars.len() {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        if chars[i] != '.' {
            return Err(tf!("Atteso '.' alla posizione {n}", n = i));
        }
        i += 1;
        let start = i;
        while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
            i += 1;
        }
        let m: String = chars[start..i].iter().collect();
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() || chars[i] != '(' {
            // db.a.b style collection names with dots
            if calls.is_empty() {
                return parse(&format!("db.getCollection(\"{}.{}\"){}", name, m, chars[i..].iter().collect::<String>()));
            }
            return Err(tf!("Atteso '(' dopo {metodo}", metodo = m));
        }
        let end = find_close(&chars, i)?;
        let args = parse_args(&chars[i + 1..end].iter().collect::<String>())?;
        calls.push((m, args));
        i = end + 1;
    }
    if calls.is_empty() {
        calls.push(("find".into(), vec![]));
    }
    Ok(ShellCmd::Coll { name, calls })
}

fn unquote(s: &str) -> Result<String, String> {
    let v: Value = serde_json::from_str(&js_to_json(s)?).map_err(|e| e.to_string())?;
    v.as_str().map(|s| s.to_string()).ok_or_else(|| t!("atteso un nome tra virgolette").into())
}

fn find_close(chars: &[char], open: usize) -> Result<usize, String> {
    let mut depth = 0;
    let mut i = open;
    while i < chars.len() {
        let c = chars[i];
        if c == '"' || c == '\'' {
            i += 1;
            while i < chars.len() && chars[i] != c {
                if chars[i] == '\\' {
                    i += 1;
                }
                i += 1;
            }
        } else if c == '(' || c == '[' || c == '{' {
            depth += 1;
        } else if c == ')' || c == ']' || c == '}' {
            depth -= 1;
            if depth == 0 {
                return Ok(i);
            }
        }
        i += 1;
    }
    Err(t!("Parentesi non chiusa").into())
}

fn parse_args(s: &str) -> Result<Vec<Value>, String> {
    if s.trim().is_empty() {
        return Ok(vec![]);
    }
    let json = js_to_json(&format!("[{s}]"))?;
    match serde_json::from_str::<Value>(&json) {
        Ok(Value::Array(a)) => Ok(a),
        Ok(_) => Err(t!("argomenti non validi").into()),
        Err(e) => Err(tf!("Argomenti non validi: {errore}", errore = e)),
    }
}

/// JavaScript object notation → JSON (extended JSON for the shell helpers).
pub fn js_to_json(src: &str) -> Result<String, String> {
    let c: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len() + 16);
    let mut i = 0;
    let n = c.len();
    let last_sig = |out: &String| out.trim_end().chars().last().unwrap_or('[');
    while i < n {
        let ch = c[i];
        if ch.is_whitespace() {
            out.push(ch);
            i += 1;
        } else if ch == '"' || ch == '\'' {
            let (s, next) = read_string(&c, i)?;
            out.push_str(&serde_json::to_string(&s).unwrap());
            i = next;
        } else if ch.is_ascii_digit() || ((ch == '-' || ch == '.') && i + 1 < n && c[i + 1].is_ascii_digit()) {
            let start = i;
            i += 1;
            while i < n && (c[i].is_ascii_alphanumeric() || c[i] == '.' || ((c[i] == '+' || c[i] == '-') && matches!(c[i - 1], 'e' | 'E'))) {
                i += 1;
            }
            let num: String = c[start..i].iter().collect();
            let num = if num.starts_with('.') { format!("0{num}") } else if num.starts_with("-.") { format!("-0{}", &num[1..]) } else { num };
            out.push_str(&num);
        } else if ch.is_alphabetic() || ch == '_' || ch == '$' {
            let start = i;
            while i < n && (c[i].is_alphanumeric() || c[i] == '_' || c[i] == '$') {
                i += 1;
            }
            let ident: String = c[start..i].iter().collect();
            let mut j = i;
            while j < n && c[j].is_whitespace() {
                j += 1;
            }
            let is_call = j < n && c[j] == '(';
            match ident.as_str() {
                "true" | "false" | "null" => out.push_str(&ident),
                "undefined" => out.push_str("null"),
                "new" => {}
                "Infinity" => out.push_str("{\"$numberDouble\":\"Infinity\"}"),
                "NaN" => out.push_str("{\"$numberDouble\":\"NaN\"}"),
                _ if is_call => {
                    let end = find_close(&c, j)?;
                    let inner: String = c[j + 1..end].iter().collect();
                    let inner = inner.trim();
                    let arg = if inner.is_empty() {
                        None
                    } else {
                        let v: Value = serde_json::from_str(&js_to_json(inner)?).map_err(|e| e.to_string())?;
                        Some(match v {
                            Value::String(s) => s,
                            other => other.to_string(),
                        })
                    };
                    let a = arg.clone().unwrap_or_default();
                    let q = |s: &str| serde_json::to_string(s).unwrap();
                    let v = match ident.as_str() {
                        "ObjectId" => {
                            if arg.is_some() {
                                format!("{{\"$oid\":{}}}", q(&a))
                            } else {
                                format!("{{\"$oid\":{}}}", q(&mongodb::bson::oid::ObjectId::new().to_hex()))
                            }
                        }
                        "ISODate" | "Date" => {
                            let d = if a.is_empty() { chrono::Utc::now().to_rfc3339() } else { normalize_date(&a) };
                            format!("{{\"$date\":{}}}", q(&d))
                        }
                        "NumberLong" => format!("{{\"$numberLong\":{}}}", q(&a)),
                        "NumberInt" => a.clone(),
                        "NumberDecimal" => format!("{{\"$numberDecimal\":{}}}", q(&a)),
                        other => return Err(tf!("Funzione {nome}() non supportata negli argomenti", nome = other)),
                    };
                    out.push_str(&v);
                    i = end + 1;
                }
                _ => out.push_str(&serde_json::to_string(&ident).unwrap()),
            }
        } else if ch == '/' && matches!(last_sig(&out), ':' | ',' | '[' | '(') {
            // regex literal
            let mut j = i + 1;
            let mut pat = String::new();
            while j < n && c[j] != '/' {
                if c[j] == '\\' && j + 1 < n {
                    pat.push(c[j]);
                    j += 1;
                }
                pat.push(c[j]);
                j += 1;
            }
            j += 1;
            let mut flags = String::new();
            while j < n && c[j].is_alphabetic() {
                flags.push(c[j]);
                j += 1;
            }
            out.push_str(&format!(
                "{{\"$regularExpression\":{{\"pattern\":{},\"options\":{}}}}}",
                serde_json::to_string(&pat).unwrap(),
                serde_json::to_string(&flags).unwrap()
            ));
            i = j;
        } else if ch == ',' {
            let mut j = i + 1;
            while j < n && c[j].is_whitespace() {
                j += 1;
            }
            if j < n && (c[j] == '}' || c[j] == ']') {
                i += 1; // trailing comma
            } else {
                out.push(',');
                i += 1;
            }
        } else {
            out.push(ch);
            i += 1;
        }
    }
    Ok(out)
}

fn normalize_date(s: &str) -> String {
    if let Ok(d) = chrono::DateTime::parse_from_rfc3339(s) {
        return d.to_rfc3339();
    }
    if let Ok(d) = chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S") {
        return d.and_utc().to_rfc3339();
    }
    if let Ok(d) = chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S") {
        return d.and_utc().to_rfc3339();
    }
    if let Ok(d) = chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        return d.and_hms_opt(0, 0, 0).unwrap().and_utc().to_rfc3339();
    }
    s.to_string()
}

fn read_string(c: &[char], start: usize) -> Result<(String, usize), String> {
    let q = c[start];
    let mut s = String::new();
    let mut i = start + 1;
    while i < c.len() {
        let ch = c[i];
        if ch == '\\' && i + 1 < c.len() {
            let e = c[i + 1];
            match e {
                'n' => s.push('\n'),
                't' => s.push('\t'),
                'r' => s.push('\r'),
                'u' if i + 5 < c.len() => {
                    let h: String = c[i + 2..i + 6].iter().collect();
                    if let Some(ch) = u32::from_str_radix(&h, 16).ok().and_then(char::from_u32) {
                        s.push(ch);
                    }
                    i += 6;
                    continue;
                }
                other => s.push(other),
            }
            i += 2;
            continue;
        }
        if ch == q {
            return Ok((s, i + 1));
        }
        s.push(ch);
        i += 1;
    }
    Err(t!("Stringa non chiusa").into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn converts() {
        let j = js_to_json("{name: 'Ann', age: {$gt: 3}, id: ObjectId('5f1d7f3e2b8c9a0012345678'), r: /ab+c/i, }").unwrap();
        let v: Value = serde_json::from_str(&j).unwrap();
        assert_eq!(v["name"], "Ann");
        assert_eq!(v["age"]["$gt"], 3);
        assert_eq!(v["id"]["$oid"], "5f1d7f3e2b8c9a0012345678");
        assert_eq!(v["r"]["$regularExpression"]["options"], "i");
    }
    #[test]
    fn parses() {
        match parse("db.users.find({a:1}).sort({b:-1}).limit(5)").unwrap() {
            ShellCmd::Coll { name, calls } => {
                assert_eq!(name, "users");
                assert_eq!(calls.len(), 3);
                assert_eq!(calls[2].1[0], 5);
            }
            _ => panic!(),
        }
        assert!(matches!(parse("show dbs").unwrap(), ShellCmd::ShowDbs));
        match parse("db.getCollection('a.b').countDocuments()").unwrap() {
            ShellCmd::Coll { name, .. } => assert_eq!(name, "a.b"),
            _ => panic!(),
        }
        assert_eq!(split_statements("db.a.find()\n  .limit(2)\nshow dbs").len(), 2);
    }
}
