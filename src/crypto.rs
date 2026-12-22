//! Buyer data at rest: AES-256-GCM per field, bound to organizer and field, and a keyed hash for finding an
//! exact email address. The key comes from the operator (`BESTIX_DATA_KEY`), never from the database.
//! Without it the data cannot be read again.

use crate::error::{Error, Result};
use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit as _, Nonce};
use hmac::{Hmac, KeyInit, Mac};
use rand::RngCore;
use sha2::Sha256;

const NONCE: usize = 12;

#[derive(Clone)]
pub struct DataKey {
    encrypt: [u8; 32],
    lookup: [u8; 32],
}

fn mac(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut mac =
        <Hmac<Sha256> as KeyInit>::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(message);
    mac.finalize().into_bytes().into()
}

fn unreadable() -> Error {
    Error::Invalid("Diese Daten lassen sich mit dem hinterlegten Schlüssel nicht lesen.")
}

impl DataKey {
    /// 64 hex characters (32 bytes).
    pub fn parse(hex: &str) -> std::result::Result<Self, String> {
        let hex = hex.trim();
        let wrong = || "BESTIX_DATA_KEY must be 64 hex characters".to_string();
        if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(wrong());
        }
        let mut master = [0u8; 32];
        for (i, byte) in master.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).map_err(|_| wrong())?;
        }
        Ok(Self {
            encrypt: mac(&master, b"bestix/encrypt"),
            lookup: mac(&master, b"bestix/lookup"),
        })
    }

    /// A further key for another purpose, the same in every replica.
    pub fn derived(&self, purpose: &str) -> [u8; 32] {
        mac(&self.lookup, purpose.as_bytes())
    }

    /// Tells two keys apart without revealing either.
    pub fn fingerprint(&self) -> String {
        mac(&self.lookup, b"fingerprint")
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    /// Search value of an address within one organizer; case and surrounding spaces do not matter.
    pub fn lookup(&self, organizer: u64, email: &str) -> [u8; 32] {
        let email = email.trim().to_lowercase();
        mac(&self.lookup, format!("{organizer}\0{email}").as_bytes())
    }

    fn cipher(&self) -> Aes256Gcm {
        Aes256Gcm::new_from_slice(&self.encrypt).expect("32 byte key")
    }

    /// Nonce followed by the ciphertext.
    pub fn encrypt(&self, organizer: u64, field: &str, plain: &str) -> Result<Vec<u8>> {
        let mut nonce = [0u8; NONCE];
        rand::rng().fill_bytes(&mut nonce);
        let aad = format!("{organizer}:{field}");
        let payload = Payload {
            msg: plain.as_bytes(),
            aad: aad.as_bytes(),
        };
        let sealed = self
            .cipher()
            .encrypt(Nonce::from_slice(&nonce), payload)
            .map_err(|_| unreadable())?;
        Ok([nonce.as_slice(), &sealed].concat())
    }

    pub fn decrypt(&self, organizer: u64, field: &str, sealed: &[u8]) -> Result<String> {
        if sealed.len() < NONCE {
            return Err(unreadable());
        }
        let (nonce, sealed) = sealed.split_at(NONCE);
        let aad = format!("{organizer}:{field}");
        let payload = Payload {
            msg: sealed,
            aad: aad.as_bytes(),
        };
        let plain = self
            .cipher()
            .decrypt(Nonce::from_slice(nonce), payload)
            .map_err(|_| unreadable())?;
        String::from_utf8(plain).map_err(|_| unreadable())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_is_bound_to_organizer_and_field() {
        let k = DataKey::parse(&"ab".repeat(32)).unwrap();
        let sealed = k.encrypt(1, "name", "Robin").unwrap();
        assert_eq!(k.decrypt(1, "name", &sealed).unwrap(), "Robin");
        assert!(k.decrypt(2, "name", &sealed).is_err());
        assert!(k.decrypt(1, "email", &sealed).is_err());
        assert_ne!(sealed, k.encrypt(1, "name", "Robin").unwrap());
        assert_ne!(k.lookup(1, "a@example.test"), k.lookup(2, "a@example.test"));
        assert_eq!(
            k.lookup(1, "A@example.test "),
            k.lookup(1, "a@example.test")
        );
        assert!(DataKey::parse("ab").is_err());
        assert!(DataKey::parse(&"zz".repeat(32)).is_err());
    }
}
