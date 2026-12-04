//! Server-side protection for customer data (the Worker only).
//!
//! - [`Keyring`]: AES-256-GCM encryption of personal fields. Each value gets a fresh random
//!   96-bit nonce and is stored as `v1.<key_id>.<base64url(nonce || ciphertext)>`. The key id
//!   picks the key on decryption, so keys can be rotated: the current key encrypts, the current
//!   or the previous key decrypts, and the Worker's rotate endpoint re-encrypts old rows.
//!   The `v1.<key_id>` prefix is bound to the ciphertext as associated data.
//! - [`hmac_hex`] / [`email_hmac`]: keyed hashes (HMAC-SHA256, hex) for looking up an order by
//!   email and for rate-limit keys, so neither emails nor IP addresses are stored in the clear.
//! - [`new_status_token`] / [`token_hash`]: 32 random bytes (base64url) for status links; only
//!   the SHA-256 is stored.
//! - [`new_order_number`]: `HH-` and 8 random Crockford base32 characters.
//! - [`ct_eq`]: constant-time comparison.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use std::fmt;

const VERSION: &str = "v1";
const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;
const MAX_KEY_ID_LEN: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CryptoError {
    /// A key from the environment isn't base64 of 32 bytes, or its id is unusable.
    BadKey(String),
    /// The stored value isn't in the `v1.<key_id>.<data>` format.
    Malformed,
    /// No key with this id is loaded.
    UnknownKey(String),
    /// Wrong key or tampered data.
    Decrypt,
    /// The system random source failed.
    Random,
}

impl fmt::Display for CryptoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CryptoError::BadKey(m) => write!(f, "bad key: {m}"),
            CryptoError::Malformed => f.write_str("malformed ciphertext"),
            CryptoError::UnknownKey(id) => write!(f, "no key loaded with id {id:?}"),
            CryptoError::Decrypt => f.write_str("decryption failed"),
            CryptoError::Random => f.write_str("random source failed"),
        }
    }
}

impl std::error::Error for CryptoError {}

/// Fills `buf` from the system's secure random source (`crypto.getRandomValues` on wasm32).
pub fn fill_random(buf: &mut [u8]) -> Result<(), CryptoError> {
    getrandom::getrandom(buf).map_err(|_| CryptoError::Random)
}

/// N bytes straight from the secure random source, with no placeholder value written first.
pub fn random_bytes<const N: usize>() -> Result<[u8; N], CryptoError> {
    let mut b = [core::mem::MaybeUninit::<u8>::uninit(); N];
    let filled = getrandom::getrandom_uninit(&mut b).map_err(|_| CryptoError::Random)?;
    <[u8; N]>::try_from(&*filled).map_err(|_| CryptoError::Random)
}

/// Decodes a key from the environment: standard or URL-safe base64, padded or not, 32 bytes.
pub fn decode_key(b64: &str) -> Result<[u8; 32], CryptoError> {
    let t = b64.trim();
    let bytes = STANDARD
        .decode(t)
        .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(t))
        .or_else(|_| URL_SAFE_NO_PAD.decode(t.trim_end_matches('=')))
        .map_err(|_| CryptoError::BadKey("not base64".into()))?;
    bytes
        .try_into()
        .map_err(|v: Vec<u8>| CryptoError::BadKey(format!("{} bytes, need 32", v.len())))
}

fn check_key_id(id: &str) -> Result<(), CryptoError> {
    let ok = !id.is_empty()
        && id.len() <= MAX_KEY_ID_LEN
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if ok {
        Ok(())
    } else {
        Err(CryptoError::BadKey(format!(
            "key id {id:?} must be 1-32 of [A-Za-z0-9_-]"
        )))
    }
}

struct Key {
    id: String,
    cipher: Aes256Gcm,
}

impl Key {
    fn new(id: &str, key: &[u8; 32]) -> Result<Self, CryptoError> {
        check_key_id(id)?;
        Ok(Key {
            id: id.to_string(),
            cipher: Aes256Gcm::new(key.into()),
        })
    }
}

/// The current encryption key and, during a rotation, the previous one.
pub struct Keyring {
    current: Key,
    previous: Option<Key>,
}

impl fmt::Debug for Keyring {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Keyring")
            .field("current_id", &self.current.id)
            .field("previous_id", &self.previous.as_ref().map(|k| &k.id))
            .finish()
    }
}

impl Keyring {
    pub fn new(current_id: &str, current: &[u8; 32]) -> Result<Self, CryptoError> {
        Ok(Keyring {
            current: Key::new(current_id, current)?,
            previous: None,
        })
    }

    pub fn with_previous(mut self, id: &str, key: &[u8; 32]) -> Result<Self, CryptoError> {
        if id == self.current.id {
            return Err(CryptoError::BadKey(
                "the previous key needs a different id from the current one".into(),
            ));
        }
        self.previous = Some(Key::new(id, key)?);
        Ok(self)
    }

    /// From the Worker's environment: `PII_ENC_KEY` (base64), `PII_ENC_KEY_ID` (default "1"),
    /// optional `PII_ENC_KEY_PREV` and `PII_ENC_KEY_PREV_ID`.
    pub fn from_env_values(
        key_b64: &str,
        key_id: Option<&str>,
        prev_b64: Option<&str>,
        prev_id: Option<&str>,
    ) -> Result<Self, CryptoError> {
        let id = key_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("1");
        let ring = Keyring::new(id, &decode_key(key_b64)?)?;
        match prev_b64.map(str::trim).filter(|s| !s.is_empty()) {
            None => Ok(ring),
            Some(p) => {
                let pid = prev_id
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        CryptoError::BadKey(
                            "PII_ENC_KEY_PREV is set but PII_ENC_KEY_PREV_ID isn't".into(),
                        )
                    })?;
                ring.with_previous(pid, &decode_key(p)?)
            }
        }
    }

    pub fn current_id(&self) -> &str {
        &self.current.id
    }

    pub fn encrypt(&self, plaintext: &str) -> Result<String, CryptoError> {
        let nonce: [u8; NONCE_LEN] = random_bytes()?;
        let prefix = format!("{VERSION}.{}", self.current.id);
        let ct = self
            .current
            .cipher
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: plaintext.as_bytes(),
                    aad: prefix.as_bytes(),
                },
            )
            .map_err(|_| CryptoError::Decrypt)?;
        let mut blob = Vec::with_capacity(NONCE_LEN + ct.len());
        blob.extend_from_slice(&nonce);
        blob.extend_from_slice(&ct);
        Ok(format!("{prefix}.{}", URL_SAFE_NO_PAD.encode(blob)))
    }

    /// The key id a stored value was encrypted with.
    pub fn key_id_of(stored: &str) -> Result<&str, CryptoError> {
        let mut parts = stored.splitn(3, '.');
        match (parts.next(), parts.next(), parts.next()) {
            (Some(VERSION), Some(id), Some(_)) if !id.is_empty() => Ok(id),
            _ => Err(CryptoError::Malformed),
        }
    }

    /// True when the value was encrypted with a key other than the current one.
    pub fn needs_rotation(&self, stored: &str) -> bool {
        Self::key_id_of(stored)
            .map(|id| id != self.current.id)
            .unwrap_or(true)
    }

    pub fn decrypt(&self, stored: &str) -> Result<String, CryptoError> {
        let mut parts = stored.splitn(3, '.');
        let (Some(VERSION), Some(id), Some(data)) = (parts.next(), parts.next(), parts.next())
        else {
            return Err(CryptoError::Malformed);
        };
        let key = if id == self.current.id {
            &self.current
        } else {
            match &self.previous {
                Some(k) if k.id == id => k,
                _ => return Err(CryptoError::UnknownKey(id.to_string())),
            }
        };
        let blob = URL_SAFE_NO_PAD
            .decode(data)
            .map_err(|_| CryptoError::Malformed)?;
        if blob.len() < NONCE_LEN + TAG_LEN {
            return Err(CryptoError::Malformed);
        }
        let (nonce, ct) = blob.split_at(NONCE_LEN);
        let aad = format!("{VERSION}.{id}");
        let pt = key
            .cipher
            .decrypt(
                Nonce::from_slice(nonce),
                Payload {
                    msg: ct,
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| CryptoError::Decrypt)?;
        String::from_utf8(pt).map_err(|_| CryptoError::Decrypt)
    }

    /// Decrypts with whichever key fits and encrypts again with the current key.
    pub fn reencrypt(&self, stored: &str) -> Result<String, CryptoError> {
        self.encrypt(&self.decrypt(stored)?)
    }

    /// Encrypts binary data (a proof image): `"v1.<key_id>."` in ASCII, then nonce and
    /// ciphertext as raw bytes, so a BLOB column doesn't grow by base64's third.
    pub fn encrypt_bytes(&self, plaintext: &[u8]) -> Result<Vec<u8>, CryptoError> {
        let nonce: [u8; NONCE_LEN] = random_bytes()?;
        let prefix = format!("{VERSION}.{}", self.current.id);
        let aad = format!("{prefix}.bin");
        let ct = self
            .current
            .cipher
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: plaintext,
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| CryptoError::Decrypt)?;
        let mut out = Vec::with_capacity(prefix.len() + 1 + NONCE_LEN + ct.len());
        out.extend_from_slice(prefix.as_bytes());
        out.push(b'.');
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&ct);
        Ok(out)
    }

    /// The key id binary data was encrypted with.
    pub fn key_id_of_bytes(stored: &[u8]) -> Result<&str, CryptoError> {
        let rest = stored
            .strip_prefix(VERSION.as_bytes())
            .and_then(|r| r.strip_prefix(b"."))
            .ok_or(CryptoError::Malformed)?;
        let end = rest
            .iter()
            .take(MAX_KEY_ID_LEN + 1)
            .position(|&b| b == b'.')
            .ok_or(CryptoError::Malformed)?;
        let id = std::str::from_utf8(&rest[..end]).map_err(|_| CryptoError::Malformed)?;
        if id.is_empty() {
            return Err(CryptoError::Malformed);
        }
        Ok(id)
    }

    pub fn decrypt_bytes(&self, stored: &[u8]) -> Result<Vec<u8>, CryptoError> {
        let id = Self::key_id_of_bytes(stored)?;
        let start = VERSION.len() + 1 + id.len() + 1;
        let key = if id == self.current.id {
            &self.current
        } else {
            match &self.previous {
                Some(k) if k.id == id => k,
                _ => return Err(CryptoError::UnknownKey(id.to_string())),
            }
        };
        let blob = &stored[start..];
        if blob.len() < NONCE_LEN + TAG_LEN {
            return Err(CryptoError::Malformed);
        }
        let (nonce, ct) = blob.split_at(NONCE_LEN);
        let aad = format!("{VERSION}.{id}.bin");
        key.cipher
            .decrypt(
                Nonce::from_slice(nonce),
                Payload {
                    msg: ct,
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| CryptoError::Decrypt)
    }

    /// True when binary data was encrypted with a key other than the current one.
    pub fn bytes_need_rotation(&self, stored: &[u8]) -> bool {
        Self::key_id_of_bytes(stored)
            .map(|id| id != self.current.id)
            .unwrap_or(true)
    }
}

/// HMAC-SHA256 of `data`, lowercase hex.
pub fn hmac_hex(key: &[u8], data: &[u8]) -> String {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(key).expect("HMAC takes any key length");
    mac.update(data);
    hex(&mac.finalize().into_bytes())
}

/// The email as it's compared: trimmed and lowercased.
pub fn normalize_email(email: &str) -> String {
    email.trim().to_lowercase()
}

/// Keyed hash of the normalized email, used only to find an order by email.
pub fn email_hmac(key: &[u8], email: &str) -> String {
    hmac_hex(key, format!("email:{}", normalize_email(email)).as_bytes())
}

/// Keyed hash of a client's network, for rate-limit keys: see [`rate_limit_network`].
pub fn ip_hmac(key: &[u8], ip: &str) -> String {
    hmac_hex(key, format!("ip:{}", rate_limit_network(ip)).as_bytes())
}

/// What one client is counted as: an IPv4 address whole, an IPv6 address by its /64, since
/// one home or phone is usually given a whole /64 and could otherwise use a fresh address for
/// every request. Anything that doesn't parse is used as it is.
pub fn rate_limit_network(ip: &str) -> String {
    use std::net::IpAddr;
    let ip = ip.trim();
    match ip.parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) => v4.to_string(),
        Ok(IpAddr::V6(v6)) => match v6.to_ipv4_mapped() {
            Some(v4) => v4.to_string(),
            None => {
                let [a, b, c, d, ..] = v6.segments();
                format!("{a:x}:{b:x}:{c:x}:{d:x}::/64")
            }
        },
        Err(_) => ip.to_string(),
    }
}

pub fn sha256_hex(data: &[u8]) -> String {
    hex(&Sha256::digest(data))
}

/// A new status token: 32 random bytes, base64url without padding.
pub fn new_status_token() -> Result<String, CryptoError> {
    Ok(URL_SAFE_NO_PAD.encode(random_bytes::<32>()?))
}

/// What's stored for a status token: its SHA-256, hex.
pub fn token_hash(token: &str) -> String {
    sha256_hex(token.trim().as_bytes())
}

/// Crockford base32 without I, L, O, U.
pub const ORDER_ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// "HH-" and 8 random Crockford base32 characters (40 bits).
pub fn new_order_number() -> Result<String, CryptoError> {
    new_reference("HH-")
}

/// "IQ-" and 8 random Crockford base32 characters: a collaboration inquiry's reference.
pub fn new_inquiry_reference() -> Result<String, CryptoError> {
    new_reference("IQ-")
}

fn new_reference(prefix: &str) -> Result<String, CryptoError> {
    let bytes: [u8; 8] = random_bytes()?;
    let mut s = String::with_capacity(prefix.len() + 8);
    s.push_str(prefix);
    for b in bytes {
        // 256 is a multiple of 32, so masking keeps the distribution uniform.
        s.push(ORDER_ALPHABET[(b & 31) as usize] as char);
    }
    Ok(s)
}

/// Normalizes what a customer typed as an order number: trims, uppercases, maps the Crockford
/// look-alikes (O→0, I/L→1), and adds the "HH-" prefix if missing.
pub fn normalize_order_number(input: &str) -> Option<String> {
    normalize_reference(input, "HH")
}

/// Like [`normalize_order_number`] for "IQ-" inquiry references.
pub fn normalize_inquiry_reference(input: &str) -> Option<String> {
    normalize_reference(input, "IQ")
}

fn normalize_reference(input: &str, prefix: &str) -> Option<String> {
    let t = input.trim().to_ascii_uppercase();
    let body = t
        .strip_prefix(&format!("{prefix}-"))
        .or_else(|| t.strip_prefix(prefix))
        .unwrap_or(&t);
    let mapped: String = body
        .chars()
        .filter(|c| *c != '-' && *c != ' ')
        .map(|c| match c {
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        })
        .collect();
    (mapped.len() == 8 && mapped.bytes().all(|b| ORDER_ALPHABET.contains(&b)))
        .then(|| format!("{prefix}-{mapped}"))
}

/// Constant-time equality (length is not secret).
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    use subtle::ConstantTimeEq;
    a.len() == b.len() && bool::from(a.ct_eq(b))
}

pub fn hex(bytes: &[u8]) -> String {
    const H: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(H[(b >> 4) as usize] as char);
        s.push(H[(b & 15) as usize] as char);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two keys drawn at random once per test run: no key is written in the source.
    fn keys() -> &'static [[u8; 32]; 2] {
        static KEYS: std::sync::OnceLock<[[u8; 32]; 2]> = std::sync::OnceLock::new();
        KEYS.get_or_init(|| [random_bytes().unwrap(), random_bytes().unwrap()])
    }
    fn k1() -> [u8; 32] {
        keys()[0]
    }
    fn k2() -> [u8; 32] {
        keys()[1]
    }

    #[test]
    fn round_trip_and_format() {
        let ring = Keyring::new("1", &k1()).unwrap();
        let a = ring.encrypt("Sam Example").unwrap();
        let b = ring.encrypt("Sam Example").unwrap();
        assert!(a.starts_with("v1.1."));
        assert_ne!(a, b, "a fresh nonce per value");
        assert!(!a.contains("Sam"));
        assert_eq!(ring.decrypt(&a).unwrap(), "Sam Example");
        assert_eq!(ring.decrypt(&ring.encrypt("").unwrap()).unwrap(), "");
        let blob = URL_SAFE_NO_PAD
            .decode(a.splitn(3, '.').nth(2).unwrap())
            .unwrap();
        assert_eq!(blob.len(), NONCE_LEN + "Sam Example".len() + TAG_LEN);
    }

    #[test]
    fn bytes_round_trip_rotation_and_tamper() {
        let old = Keyring::new("1", &k1()).unwrap();
        let data = b"\x89PNG fake image bytes with a . in them".to_vec();
        let enc = old.encrypt_bytes(&data).unwrap();
        assert!(enc.starts_with(b"v1.1."));
        assert_eq!(enc.len(), 5 + NONCE_LEN + data.len() + TAG_LEN);
        assert_eq!(old.decrypt_bytes(&enc).unwrap(), data);
        let ring = Keyring::new("2", &k2())
            .unwrap()
            .with_previous("1", &k1())
            .unwrap();
        assert!(ring.bytes_need_rotation(&enc));
        assert_eq!(ring.decrypt_bytes(&enc).unwrap(), data);
        assert!(!ring.bytes_need_rotation(&ring.encrypt_bytes(&data).unwrap()));
        let mut bad = enc.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert_eq!(old.decrypt_bytes(&bad), Err(CryptoError::Decrypt));
        assert_eq!(
            old.decrypt_bytes(b"plain image"),
            Err(CryptoError::Malformed)
        );
        // a text value can't be read back as bytes, or the other way round
        let text = old.encrypt("x").unwrap();
        assert!(old.decrypt_bytes(text.as_bytes()).is_err());
    }

    #[test]
    fn wrong_key_fails() {
        let a = Keyring::new("1", &k1()).unwrap().encrypt("secret").unwrap();
        let other = Keyring::new("1", &k2()).unwrap();
        assert_eq!(other.decrypt(&a), Err(CryptoError::Decrypt));
        let unknown = Keyring::new("2", &k1()).unwrap();
        assert_eq!(
            unknown.decrypt(&a),
            Err(CryptoError::UnknownKey("1".into()))
        );
    }

    #[test]
    fn tampering_fails() {
        let ring = Keyring::new("1", &k1()).unwrap();
        let a = ring.encrypt("secret").unwrap();
        let mut blob = URL_SAFE_NO_PAD
            .decode(a.splitn(3, '.').nth(2).unwrap())
            .unwrap();
        let last = blob.len() - 1;
        blob[last] ^= 1;
        let tampered = format!("v1.1.{}", URL_SAFE_NO_PAD.encode(&blob));
        assert_eq!(ring.decrypt(&tampered), Err(CryptoError::Decrypt));
        blob[last] ^= 1;
        blob[0] ^= 1; // nonce
        assert_eq!(
            ring.decrypt(&format!("v1.1.{}", URL_SAFE_NO_PAD.encode(&blob))),
            Err(CryptoError::Decrypt)
        );
        // Relabelling the key id breaks the associated data even if the key is the same.
        let relabelled = Keyring::new("1", &k1())
            .unwrap()
            .with_previous("2", &k1())
            .unwrap();
        assert_eq!(
            relabelled.decrypt(&a.replacen("v1.1.", "v1.2.", 1)),
            Err(CryptoError::Decrypt)
        );
        assert_eq!(ring.decrypt("v1.1.@@@"), Err(CryptoError::Malformed));
        assert_eq!(ring.decrypt("plain text"), Err(CryptoError::Malformed));
        assert_eq!(ring.decrypt("v1.1.AAAA"), Err(CryptoError::Malformed));
    }

    #[test]
    fn rotation() {
        let old = Keyring::new("1", &k1()).unwrap();
        let stored = old.encrypt("sam@example.com").unwrap();
        let new = Keyring::new("2", &k2())
            .unwrap()
            .with_previous("1", &k1())
            .unwrap();
        assert!(new.needs_rotation(&stored));
        assert_eq!(new.decrypt(&stored).unwrap(), "sam@example.com");
        let rotated = new.reencrypt(&stored).unwrap();
        assert!(rotated.starts_with("v1.2."));
        assert!(!new.needs_rotation(&rotated));
        // Once the previous key is dropped, only rotated values still open.
        let only_new = Keyring::new("2", &k2()).unwrap();
        assert_eq!(only_new.decrypt(&rotated).unwrap(), "sam@example.com");
        assert!(only_new.decrypt(&stored).is_err());
        assert!(
            Keyring::new("1", &k1())
                .unwrap()
                .with_previous("1", &k2())
                .is_err()
        );
    }

    #[test]
    fn env_keys() {
        let b64 = STANDARD.encode(k1());
        let ring = Keyring::from_env_values(&b64, None, None, None).unwrap();
        assert_eq!(ring.current_id(), "1");
        assert!(Keyring::from_env_values("c2hvcnQ=", None, None, None).is_err());
        assert!(Keyring::from_env_values(&b64, Some("2"), Some(&b64), None).is_err());
        assert!(Keyring::from_env_values(&b64, Some("a.b"), None, None).is_err());
        let r = Keyring::from_env_values(&b64, Some("2"), Some(&STANDARD.encode(k2())), Some("1"))
            .unwrap();
        assert_eq!(r.current_id(), "2");
    }

    #[test]
    fn email_hmac_normalizes() {
        let k = b"hmac key";
        assert_eq!(
            email_hmac(k, "  Sam@Example.COM "),
            email_hmac(k, "sam@example.com")
        );
        assert_ne!(
            email_hmac(k, "sam@example.com"),
            email_hmac(b"other key", "sam@example.com")
        );
        assert_ne!(
            email_hmac(k, "sam@example.com"),
            email_hmac(k, "sam@example.org")
        );
        assert_eq!(email_hmac(k, "x@y.z").len(), 64);
        assert_ne!(ip_hmac(k, "1.2.3.4"), email_hmac(k, "1.2.3.4"));
    }

    #[test]
    fn tokens_and_numbers() {
        let t = new_status_token().unwrap();
        assert_eq!(URL_SAFE_NO_PAD.decode(&t).unwrap().len(), 32);
        assert_eq!(token_hash(&t).len(), 64);
        assert_ne!(t, new_status_token().unwrap());
        for _ in 0..200 {
            let n = new_order_number().unwrap();
            assert_eq!(n.len(), 11);
            assert!(n.starts_with("HH-"));
            assert!(n[3..].bytes().all(|b| ORDER_ALPHABET.contains(&b)));
            assert!(!n[3..].contains(['I', 'L', 'O', 'U']));
            assert_eq!(
                normalize_order_number(&n.to_lowercase()).as_deref(),
                Some(n.as_str())
            );
        }
        assert_eq!(
            normalize_order_number(" hh-7k3m9q2d ").as_deref(),
            Some("HH-7K3M9Q2D")
        );
        assert_eq!(
            normalize_order_number("7K3M9Q2O").as_deref(),
            Some("HH-7K3M9Q20")
        );
        assert_eq!(normalize_order_number("HH-123"), None);
        assert_eq!(normalize_order_number("HH-1234567U"), None);
        let iq = new_inquiry_reference().unwrap();
        assert!(iq.starts_with("IQ-") && iq.len() == 11);
        assert_eq!(
            normalize_inquiry_reference(&iq.to_lowercase()).as_deref(),
            Some(iq.as_str())
        );
    }

    #[test]
    fn constant_time_eq() {
        assert!(ct_eq(b"abc", b"abc"));
        assert!(!ct_eq(b"abc", b"abd"));
        assert!(!ct_eq(b"abc", b"abcd"));
    }
}
