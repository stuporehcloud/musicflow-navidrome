use thiserror::Error;

#[derive(Debug, Error, uniffi::Error)]
#[uniffi(flat_error)]
pub enum NaviError {
    #[error("Invalid server URL: {0}")]
    InvalidUrl(String),

    #[error("Network error: {0}")]
    Network(String),

    #[error("Connection timed out: {0}")]
    Timeout(String),

    #[error("TLS certificate verification failed: {0}")]
    TlsCertificate(String),

    #[error("Authentication failed: {0}")]
    AuthFailed(String),

    #[error("Subsonic error ({code}): {message}")]
    SubsonicApi { code: i32, message: String },

    #[error("Database error: {0}")]
    Database(String),

    #[error("Storage I/O error: {0}")]
    Io(String),

    #[error("Offline mode active or Wi-Fi required: {0}")]
    OfflineBlocked(String),

    #[error("Operation cancelled")]
    Cancelled,
}

impl From<rusqlite::Error> for NaviError {
    fn from(err: rusqlite::Error) -> Self {
        NaviError::Database(err.to_string())
    }
}

impl From<std::io::Error> for NaviError {
    fn from(err: std::io::Error) -> Self {
        NaviError::Io(err.to_string())
    }
}

impl From<url::ParseError> for NaviError {
    fn from(err: url::ParseError) -> Self {
        NaviError::InvalidUrl(err.to_string())
    }
}

impl NaviError {
    /// Classifies a reqwest error into a clear, actionable `NaviError`.
    pub fn from_reqwest(err: reqwest::Error) -> Self {
        if err.is_timeout() {
            return NaviError::Timeout(err.to_string());
        }
        let msg = err.to_string();
        let lower = msg.to_lowercase();
        if lower.contains("certificate")
            || lower.contains("unknownissuer")
            || lower.contains("invalid peer certificate")
            || lower.contains("tls")
        {
            return NaviError::TlsCertificate(msg);
        }
        NaviError::Network(msg)
    }

    /// Returns whether this error is transient and safe to retry with backoff.
    pub fn is_retryable(&self) -> bool {
        matches!(self, NaviError::Network(_) | NaviError::Timeout(_))
    }

    /// Localized user-friendly message in Italian or English.
    pub fn user_message(&self, italian: bool) -> String {
        match (self, italian) {
            (NaviError::InvalidUrl(_), true) => {
                "URL del server non valido. Controlla il formato (es. https://musica.esempio.it).".into()
            }
            (NaviError::InvalidUrl(_), false) => {
                "Invalid server URL. Check the format (e.g. https://music.example.com).".into()
            }
            (NaviError::Timeout(_), true) => {
                "Il server non ha risposto entro il tempo limite. Verifica la rete o l'indirizzo.".into()
            }
            (NaviError::Timeout(_), false) => {
                "Server timed out. Check your network connection or server address.".into()
            }
            (NaviError::TlsCertificate(_), true) => {
                "Certificato HTTPS non attendibile. Se usi un certificato self-signed, attiva l'opzione dedicata.".into()
            }
            (NaviError::TlsCertificate(_), false) => {
                "Untrusted HTTPS certificate. Enable the self-signed certificate option if applicable.".into()
            }
            (NaviError::AuthFailed(_), true) => {
                "Credenziali errate. Verifica nome utente e password.".into()
            }
            (NaviError::AuthFailed(_), false) => {
                "Invalid credentials. Check your username and password.".into()
            }
            (NaviError::SubsonicApi { code, message }, true) => {
                format!("Errore del server Navidrome ({code}): {message}")
            }
            (NaviError::SubsonicApi { code, message }, false) => {
                format!("Navidrome server error ({code}): {message}")
            }
            (NaviError::OfflineBlocked(_), true) => {
                "Connessione assente o limitata al solo Wi-Fi. Riproduzione limitata ai brani offline.".into()
            }
            (NaviError::OfflineBlocked(_), false) => {
                "Offline or Wi-Fi only restriction active. Showing local tracks only.".into()
            }
            (NaviError::Network(_), true) => {
                "Impossibile contattare il server Navidrome. Controlla la connessione di rete.".into()
            }
            (NaviError::Network(_), false) => {
                "Unable to reach the Navidrome server. Check your network connection.".into()
            }
            (other, _) => other.to_string(),
        }
    }
}

pub type NaviResult<T> = Result<T, NaviError>;
