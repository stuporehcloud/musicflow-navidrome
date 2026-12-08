use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct ServerConfig {
    pub base_url: String,
    pub username: String,
    pub accept_invalid_certs: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct ServerPingInfo {
    pub ok: bool,
    pub api_version: String,
    pub server_version: Option<String>,
    pub server_type: Option<String>,
    pub open_subsonic: bool,
    pub latency_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct Artist {
    pub id: String,
    pub name: String,
    pub album_count: u32,
    pub cover_art: Option<String>,
    pub starred: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct ArtistDetail {
    pub artist: Artist,
    pub biography: Option<String>,
    pub albums: Vec<Album>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct Album {
    pub id: String,
    pub name: String,
    pub artist: String,
    pub artist_id: Option<String>,
    pub cover_art: Option<String>,
    pub song_count: u32,
    pub duration_secs: u32,
    pub year: Option<u32>,
    pub genre: Option<String>,
    pub starred: bool,
    pub created: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct AlbumDetail {
    pub album: Album,
    pub songs: Vec<Track>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub artist_id: Option<String>,
    pub album: String,
    pub album_id: Option<String>,
    pub cover_art: Option<String>,
    pub duration_secs: u32,
    pub bit_rate: Option<u32>,
    pub bit_depth: Option<u32>,
    pub sampling_rate: Option<u32>,
    pub suffix: Option<String>,
    pub content_type: Option<String>,
    pub size_bytes: Option<u64>,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    pub year: Option<u32>,
    pub genre: Option<String>,
    pub starred: bool,
    pub created: Option<String>,
}

impl Track {
    /// Computes the Cyber-Glass compact audio quality badge (e.g. `24-BIT`, `HI-RES`, `FLAC`, `320k`).
    pub fn quality_badge(&self) -> String {
        if let Some(sr) = self.sampling_rate {
            if sr >= 88_200 {
                return "HI-RES".to_string();
            }
        }
        if let Some(bd) = self.bit_depth {
            if bd >= 24 {
                return "24-BIT".to_string();
            }
        }
        if let Some(ext) = &self.suffix {
            let upper = ext.to_ascii_uppercase();
            if upper == "FLAC" || upper == "WAV" || upper == "ALAC" {
                return upper;
            }
            if let Some(br) = self.bit_rate {
                return format!("{br}k");
            }
            return upper;
        }
        if let Some(br) = self.bit_rate {
            return format!("{br}k");
        }
        "AUDIO".to_string()
    }

    pub fn is_lossless(&self) -> bool {
        self.suffix
            .as_deref()
            .map(|s| matches!(s.to_ascii_lowercase().as_str(), "flac" | "wav" | "alac" | "aiff"))
            .unwrap_or(false)
    }

    pub fn formatted_duration(&self) -> String {
        let mins = self.duration_secs / 60;
        let secs = self.duration_secs % 60;
        format!("{mins}:{secs:02}")
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct PlaylistSummary {
    pub id: String,
    pub name: String,
    pub comment: Option<String>,
    pub owner: Option<String>,
    pub public: bool,
    pub song_count: u32,
    pub duration_secs: u32,
    pub cover_art: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct PlaylistDetail {
    pub summary: PlaylistSummary,
    pub songs: Vec<Track>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct GenreItem {
    pub name: String,
    pub song_count: u32,
    pub album_count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct SearchResults {
    pub artists: Vec<Artist>,
    pub albums: Vec<Album>,
    pub songs: Vec<Track>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct StarredItems {
    pub artists: Vec<Artist>,
    pub albums: Vec<Album>,
    pub songs: Vec<Track>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct LyricLine {
    pub start_ms: Option<i64>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct TrackLyrics {
    pub synced: bool,
    pub lines: Vec<LyricLine>,
    pub plain_text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
pub enum AlbumListType {
    Newest,
    Recent,
    Frequent,
    AlphabeticalByName,
    AlphabeticalByArtist,
    Starred,
    Random,
    ByGenre,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
pub enum RepeatMode {
    Off,
    All,
    One,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
pub enum AudioQualityPreset {
    /// Original lossless file (no transcoding; `maxBitRate=0` or `download` endpoint)
    LosslessOriginal,
    /// High quality 320 kbps MP3/Opus transcoding
    High320,
    /// Balanced/Auto 192 kbps transcoding for mobile networks
    Auto192,
}

impl AudioQualityPreset {
    pub fn max_bit_rate_kbps(self) -> Option<u32> {
        match self {
            AudioQualityPreset::LosslessOriginal => Some(0),
            AudioQualityPreset::High320 => Some(320),
            AudioQualityPreset::Auto192 => Some(192),
        }
    }

    pub fn format_param(self) -> Option<&'static str> {
        match self {
            AudioQualityPreset::LosslessOriginal => Some("raw"),
            AudioQualityPreset::High320 => Some("mp3"),
            AudioQualityPreset::Auto192 => Some("mp3"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
pub enum ThemeVariant {
    /// Default `#131317` / `#0E0E12` Cyber-Glass surface
    CyberGlass,
    /// `#08070D` OLED Pure Dark void
    OledPureDark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
pub enum AppLanguage {
    Italian,
    English,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct AppSettings {
    pub stream_quality: AudioQualityPreset,
    pub download_quality: AudioQualityPreset,
    pub download_original_file: bool,
    pub cache_limit_mb: u64,
    pub download_dir: String,
    pub wifi_only: bool,
    pub replay_gain: bool,
    pub prefetch_enabled: bool,
    pub crossfade_secs: u32,
    pub theme: ThemeVariant,
    pub language: AppLanguage,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            stream_quality: AudioQualityPreset::LosslessOriginal,
            download_quality: AudioQualityPreset::LosslessOriginal,
            download_original_file: true,
            cache_limit_mb: 2048, // 2 GB default LRU audio cache
            download_dir: String::new(),
            wifi_only: false,
            replay_gain: true,
            prefetch_enabled: true,
            crossfade_secs: 0,
            theme: ThemeVariant::CyberGlass,
            language: AppLanguage::Italian,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct EqPreset {
    pub id: String,
    pub name: String,
    pub preamp_db: f32,
    pub gains_db: Vec<f32>,
    pub is_builtin: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct EqSettings {
    pub enabled: bool,
    pub preamp_db: f32,
    pub gains_db: Vec<f32>,
    pub active_preset_id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
pub enum DownloadStatus {
    Queued,
    Downloading,
    Paused,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct DownloadItem {
    pub track_id: String,
    pub track: Track,
    pub group_name: Option<String>,
    pub status: DownloadStatus,
    pub bytes_downloaded: u64,
    pub total_bytes: u64,
    pub local_path: Option<String>,
    pub error_message: Option<String>,
    pub retry_count: u32,
    pub updated_at_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct StorageStats {
    pub cache_used_bytes: u64,
    pub cache_limit_bytes: u64,
    pub cover_cache_bytes: u64,
    pub offline_downloads_bytes: u64,
    pub cached_tracks_count: u32,
    pub offline_tracks_count: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
pub enum WishlistStatus {
    PendingOnServer,
    AvailableOnServer,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct WishlistItem {
    pub id: i64,
    pub title: String,
    pub artist: String,
    pub item_kind: String,
    pub notes: String,
    pub status: WishlistStatus,
    pub matched_track_id: Option<String>,
    pub matched_album_id: Option<String>,
    pub matched_quality: Option<String>,
    pub created_at_ms: i64,
    pub checked_at_ms: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
pub enum PlaybackSourceKind {
    OfflineDownload { path: String },
    DiskCache { path: String },
    RemoteStream { url: String, cache_target_path: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
pub enum BridgeJobStatus {
    Idle,
    Queued,
    Downloading,
    Scanning,
    Completed,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct OnlineTrack {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_secs: u32,
    pub cover_url: String,
    pub source_url: String,
    pub already_in_library: bool,
    pub matched_track_id: Option<String>,
    pub job_id: Option<String>,
    pub job_status: BridgeJobStatus,
}

impl OnlineTrack {
    pub fn formatted_duration(&self) -> String {
        let mins = self.duration_secs / 60;
        let secs = self.duration_secs % 60;
        format!("{mins}:{secs:02}")
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct BridgeDownloadJob {
    pub job_id: String,
    pub track_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub status: BridgeJobStatus,
    pub message: String,
    pub error: Option<String>,
    pub matched_track_id: Option<String>,
}
