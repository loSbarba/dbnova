//! Dbnova's own error messages that the app has to recognise again later inside a longer text:
//! a driver wraps them, or they come back from a connection's thread as plain text. Each one is
//! written once here: `fill` builds it in the language on screen and `says` recognises it in any
//! language, so what depends on it (opening the connection again, the certificate window, the
//! message in plain words) works the same whatever its words are.

/// MongoDB before 4.4: the connection broke while sending or reading.
pub const LOST: &str = tn!("Connessione interrotta: {errore}");
/// MongoDB before 4.4: no way to log in worked.
pub const LOGIN_FAILED: &str = tn!("Accesso non riuscito ({motivo})");
/// SQL Server: the address didn't answer in time.
pub const CONNECT_TIMEOUT: &str = tn!("Tempo scaduto durante la connessione");
/// An address that didn't answer in time (the reason inside other messages).
pub const TIMED_OUT: &str = tn!("tempo scaduto");
pub const NO_LOCALHOST: &str = tn!("Nessuna risposta su localhost:{porta} (provati 127.0.0.1 e ::1): {motivo}");
pub const NOT_FOUND: &str = tn!("Indirizzo non trovato: {host}");
/// The certificate isn't the one the person trusted.
pub const CERT_CHANGED: &str = tn!("il certificato del server è cambiato: impronta {nuova} invece di quella fidata {fidata}");
pub const CA_UNREADABLE: &str = tn!("File CA {file}: certificato non leggibile");
pub const CA_EMPTY: &str = tn!("File CA {file}: nessun certificato PEM trovato");
/// The SSH connection behind a tunnel is gone: "connection closed" is there in every language.
pub const TUNNEL_CLOSED: &str = tn!("Tunnel SSH chiuso: connection closed");

/// Whether a longer text contains one of these messages, whatever its values and language.
pub use crate::i18n::says;

/// The message with its values, in the language on screen.
pub fn fill(message: &'static str, values: &[(&str, &dyn std::fmt::Display)]) -> String {
    crate::i18n::fill(crate::i18n::tr(message), values)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_recognised_inside_a_longer_text() {
        let e = format!("DriverError {{ {} }}", fill(NO_LOCALHOST, &[("porta", &5432), ("motivo", &"x")]));
        assert!(says(&e, NO_LOCALHOST) && !says(&e, NOT_FOUND) && !says(&e, LOST));
        assert!(says("unexpected error: Il certificato del server è cambiato: impronta AA invece di quella fidata BB", CERT_CHANGED));
        // only with all its parts
        assert!(!says("il certificato del server è cambiato", CERT_CHANGED));
    }
}
