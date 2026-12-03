use md5::{Digest, Md5};
use rand::RngCore;
use std::fmt;

pub const SUBSONIC_API_VERSION: &str = "1.16.1";
pub const CLIENT_NAME: &str = "MusicFlow";

/// Generates a 12-hex-character CSPRNG salt for Subsonic token authentication.
pub fn generate_salt() -> String {
    let mut bytes = [0u8; 6];
    rand::thread_rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}

/// Computes `md5(password + salt)` as lowercase hexadecimal, per Subsonic API >= 1.13.0.
pub fn compute_subsonic_token(password: &str, salt: &str) -> String {
    let mut hasher = Md5::new();
    hasher.update(password.as_bytes());
    hasher.update(salt.as_bytes());
    hex::encode(hasher.finalize())
}

/// Holds user credentials in memory without ever exposing the plaintext password via Debug or URLs.
#[derive(Clone)]
pub struct SubsonicCredentials {
    pub username: String,
    password: String,
}

impl fmt::Debug for SubsonicCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SubsonicCredentials")
            .field("username", &self.username)
            .field("password", &"<redacted>")
            .finish()
    }
}

impl SubsonicCredentials {
    pub fn new(username: impl Into<String>, password: impl Into<String>) -> Self {
        Self {
            username: username.into(),
            password: password.into(),
        }
    }

    /// Generates standard Subsonic authentication query parameters using a fresh random salt.
    /// Never includes `p=` or plaintext password.
    pub fn auth_query_pairs(&self) -> Vec<(String, String)> {
        let salt = generate_salt();
        self.auth_query_pairs_with_salt(&salt)
    }

    /// Deterministic variant for unit testing token+salt generation.
    pub fn auth_query_pairs_with_salt(&self, salt: &str) -> Vec<(String, String)> {
        let token = compute_subsonic_token(&self.password, salt);
        vec![
            ("u".to_string(), self.username.clone()),
            ("t".to_string(), token),
            ("s".to_string(), salt.to_string()),
            ("v".to_string(), SUBSONIC_API_VERSION.to_string()),
            ("c".to_string(), CLIENT_NAME.to_string()),
            ("f".to_string(), "json".to_string()),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_subsonic_md5_token_official_vector() {
        // Official Subsonic documentation vector: password "sesame" + salt "c19b2d"
        // md5("sesamec19b2d") = "26719a1196d2a940705a59634eb18eab"
        let token = compute_subsonic_token("sesame", "c19b2d");
        assert_eq!(token, "26719a1196d2a940705a59634eb18eab");
    }

    #[test]
    fn test_auth_query_never_exposes_plaintext_password() {
        let secret = "SuperSecretNavidromePass!2026";
        let creds = SubsonicCredentials::new("demo_user", secret);

        let pairs = creds.auth_query_pairs();
        let serialized: String = pairs
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("&");

        assert!(!serialized.contains(secret));
        assert!(!pairs.iter().any(|(k, _)| k == "p"));
        assert!(pairs.iter().any(|(k, v)| k == "u" && v == "demo_user"));
        assert!(pairs.iter().any(|(k, v)| k == "f" && v == "json"));

        // Verify salt is distinct across calls
        let pairs2 = creds.auth_query_pairs();
        let salt1 = pairs.iter().find(|(k, _)| k == "s").unwrap().1.clone();
        let salt2 = pairs2.iter().find(|(k, _)| k == "s").unwrap().1.clone();
        assert_ne!(salt1, salt2);
        assert_eq!(salt1.len(), 12);

        // Verify Debug redaction
        let dbg = format!("{creds:?}");
        assert!(!dbg.contains(secret));
        assert!(dbg.contains("<redacted>"));
    }
}
