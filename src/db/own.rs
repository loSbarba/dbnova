//! Dbnova's own error messages that the app has to recognise again later inside a longer text:
//! a driver wraps them, or they come back from a connection's thread as plain text. Each one is
//! written once here: `fill` builds it and `says` recognises it, so its words can change
//! without breaking what depends on it (opening the connection again, the certificate window,
//! the message in plain words).

/// MongoDB before 4.4: the connection broke while sending or reading.
pub const LOST: &str = "Connessione interrotta: {errore}";
/// MongoDB before 4.4: no way to log in worked.
pub const LOGIN_FAILED: &str = "Accesso non riuscito ({motivo})";
/// SQL Server: the address didn't answer in time.
pub const CONNECT_TIMEOUT: &str = "Tempo scaduto durante la connessione";
/// An address that didn't answer in time (the reason inside other messages).
pub const TIMED_OUT: &str = "tempo scaduto";
pub const NO_LOCALHOST: &str = "Nessuna risposta su localhost:{porta} (provati 127.0.0.1 e ::1): {motivo}";
pub const NOT_FOUND: &str = "Indirizzo non trovato: {host}";
/// The certificate isn't the one the person trusted.
pub const CERT_CHANGED: &str = "il certificato del server è cambiato: impronta {nuova} invece di quella fidata {fidata}";
pub const CA_UNREADABLE: &str = "File CA {file}: certificato non leggibile";
pub const CA_EMPTY: &str = "File CA {file}: nessun certificato PEM trovato";

/// The message with its values: one pass, so a value that contains `{something}` stays as it is.
pub fn fill(template: &str, values: &[(&str, &dyn std::fmt::Display)]) -> String {
    let mut out = String::with_capacity(template.len() + 32);
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        let Some(len) = rest[open..].find('}') else { break };
        let name = &rest[open + 1..open + len];
        out.push_str(&rest[..open]);
        match values.iter().find(|v| v.0 == name) {
            Some((_, v)) => out.push_str(&v.to_string()),
            None => out.push_str(&rest[open..=open + len]),
        }
        rest = &rest[open + len + 1..];
    }
    out.push_str(rest);
    out
}

/// `text` contains this message, whatever its values are.
pub fn says(text: &str, template: &str) -> bool {
    has_pieces(&text.to_lowercase(), &template.to_lowercase())
}

/// The fixed parts of `template`, in order, inside `text`.
fn has_pieces(text: &str, template: &str) -> bool {
    let mut at = 0;
    let mut rest = template;
    loop {
        let (piece, next) = match rest.find('{') {
            Some(open) => (&rest[..open], rest[open..].find('}').map(|len| &rest[open + len + 1..])),
            None => (rest, None),
        };
        match text[at..].find(piece) {
            Some(n) => at += n + piece.len(),
            None => return false,
        }
        match next {
            Some(r) => rest = r,
            None => return true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_put_in_once() {
        assert_eq!(fill(NOT_FOUND, &[("host", &"db1.example.com")]), "Indirizzo non trovato: db1.example.com");
        // a value that looks like a placeholder stays
        assert_eq!(fill(CERT_CHANGED, &[("nuova", &"{fidata}"), ("fidata", &"AA")]), "il certificato del server è cambiato: impronta {fidata} invece di quella fidata AA");
    }

    #[test]
    fn messages_are_recognised_inside_a_longer_text() {
        let e = format!("DriverError {{ {} }}", fill(NO_LOCALHOST, &[("porta", &5432), ("motivo", &"x")]));
        assert!(says(&e, NO_LOCALHOST) && !says(&e, NOT_FOUND) && !says(&e, LOST));
        assert!(says("unexpected error: Il certificato del server è cambiato: impronta AA invece di quella fidata BB", CERT_CHANGED));
        // only with all its parts
        assert!(!says("il certificato del server è cambiato", CERT_CHANGED));
    }
}
