//! Encryption for the password file (Linux) and for exported connections protected by a
//! password: ChaCha20-Poly1305 (authenticated: a wrong key or a changed byte is refused) from
//! `ring`, keys from a password with PBKDF2-HMAC-SHA256, randomness from the system.

use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};

pub const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 12;
/// PBKDF2 rounds for keys made from a password (OWASP 2023 value for SHA-256).
pub const PBKDF2_ROUNDS: u32 = 600_000;

pub fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut b = [0u8; N];
    getrandom::getrandom(&mut b).map_err(|e| tf!("generatore casuale non disponibile: {errore}", errore = e))?;
    Ok(b)
}

/// A key from a password and a salt.
pub fn derive(password: &str, salt: &[u8], rounds: u32) -> [u8; KEY_LEN] {
    let mut key = [0u8; KEY_LEN];
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(password.as_bytes(), salt, rounds, &mut key);
    key
}

fn cipher(key: &[u8; KEY_LEN]) -> LessSafeKey {
    LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, key).expect("32-byte key"))
}

/// Encrypts: a fresh random nonce, then the ciphertext with its tag.
pub fn seal(key: &[u8; KEY_LEN], plain: &[u8]) -> Result<Vec<u8>, String> {
    let nonce: [u8; NONCE_LEN] = random()?;
    let mut data = plain.to_vec();
    cipher(key)
        .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::empty(), &mut data)
        .map_err(|_| t!("cifratura non riuscita").to_string())?;
    let mut out = nonce.to_vec();
    out.extend_from_slice(&data);
    Ok(out)
}

/// Decrypts what `seal` made. Fails (without saying more) on a wrong key or altered data.
pub fn open(key: &[u8; KEY_LEN], sealed: &[u8]) -> Result<Vec<u8>, ()> {
    if sealed.len() < NONCE_LEN + 16 {
        return Err(());
    }
    let (nonce, rest) = sealed.split_at(NONCE_LEN);
    let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| ())?;
    let mut data = rest.to_vec();
    let plain = cipher(key).open_in_place(nonce, Aad::empty(), &mut data).map_err(|_| ())?;
    Ok(plain.to_vec())
}

pub fn b64(data: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(data)
}

pub fn unb64(text: &str) -> Result<Vec<u8>, String> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.decode(text.trim()).map_err(|_| t!("dati non validi").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seals_and_refuses_wrong_keys_or_changes() {
        let key = derive("una password", b"sale-di-prova", 1000);
        let sealed = seal(&key, b"segreto").unwrap();
        assert_eq!(open(&key, &sealed).unwrap(), b"segreto");
        // a fresh nonce every time
        assert_ne!(seal(&key, b"segreto").unwrap(), sealed);
        assert!(open(&derive("altra", b"sale-di-prova", 1000), &sealed).is_err());
        let mut changed = sealed.clone();
        *changed.last_mut().unwrap() ^= 1;
        assert!(open(&key, &changed).is_err());
        assert!(open(&key, b"corto").is_err());
        assert_eq!(unb64(&b64(&sealed)).unwrap(), sealed);
    }
}
