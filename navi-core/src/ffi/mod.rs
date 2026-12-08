use crate::bridge::BridgeClient;
use crate::cache::DiskCacheManager;
use crate::db::NaviDatabase;
use crate::downloads::TransferEngine;
use crate::dsp::{EqualizerEngine, SharedEqualizerHandle};
use crate::error::{NaviError, NaviResult};
use crate::i18n::{get_ui_strings, UiStrings};
use crate::models::{
    Album, AlbumDetail, AlbumListType, AppLanguage, AppSettings, Artist, ArtistDetail,
    BridgeDownloadJob, DownloadItem, EqPreset, EqSettings, GenreItem, OnlineTrack,
    PlaybackSourceKind, PlaylistDetail, PlaylistSummary, RepeatMode, SearchResults, ServerConfig,
    ServerPingInfo, StarredItems, StorageStats, Track, TrackLyrics, WishlistItem,
};
use crate::subsonic::SubsonicClient;
use crate::wishlist::WishlistService;
use jni::objects::{JClass, JObject};
use jni::sys::jint;
use jni::JNIEnv;
use parking_lot::{Mutex, RwLock};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

/// Global real-time equalizer engine used by Android's JNI Media3 AudioProcessor
/// so PCM buffers are filtered directly via zero-copy `GetDirectBufferAddress`.
static GLOBAL_ANDROID_EQ_HANDLE: OnceLock<SharedEqualizerHandle> = OnceLock::new();
static GLOBAL_ANDROID_EQ_ENGINE: OnceLock<Mutex<EqualizerEngine>> = OnceLock::new();

pub fn global_eq_handle() -> SharedEqualizerHandle {
    GLOBAL_ANDROID_EQ_HANDLE
        .get_or_init(SharedEqualizerHandle::new)
        .clone()
}

fn global_eq_engine() -> &'static Mutex<EqualizerEngine> {
    GLOBAL_ANDROID_EQ_ENGINE.get_or_init(|| Mutex::new(EqualizerEngine::new(global_eq_handle(), 48_000)))
}

/// High-level runtime shared by both `app-windows` (directly in Rust) and `app-android` (via UniFFI).
#[derive(uniffi::Object)]
pub struct NaviCoreRuntime {
    tokio_rt: tokio::runtime::Runtime,
    db: NaviDatabase,
    cache: DiskCacheManager,
    transfers: TransferEngine,
    eq_handle: SharedEqualizerHandle,
    client: RwLock<Option<SubsonicClient>>,
}

#[uniffi::export]
impl NaviCoreRuntime {
    #[uniffi::constructor]
    pub fn new(data_dir: String) -> Result<Arc<Self>, NaviError> {
        let root = PathBuf::from(&data_dir);
        std::fs::create_dir_all(&root)?;

        let tokio_rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .thread_name("navi-core-io")
            .build()
            .map_err(|e| NaviError::Io(e.to_string()))?;

        let db = NaviDatabase::open(root.join("musicflow.sqlite"))?;
        let mut settings = db.load_app_settings()?;
        if settings.download_dir.trim().is_empty() {
            settings.download_dir = root.join("downloads").to_string_lossy().to_string();
            db.save_app_settings(&settings)?;
        }

        let cache_bytes = settings.cache_limit_mb.saturating_mul(1024 * 1024);
        let cache = DiskCacheManager::new(db.clone(), root.join("cache"), cache_bytes)?;
        let transfers = TransferEngine::new(
            db.clone(),
            cache.clone(),
            PathBuf::from(&settings.download_dir),
            tokio_rt.handle().clone(),
        )?;

        let eq_handle = global_eq_handle();
        let saved_eq = db.load_eq_settings()?;
        eq_handle.update_settings(&saved_eq);

        Ok(Arc::new(Self {
            tokio_rt,
            db,
            cache,
            transfers,
            eq_handle,
            client: RwLock::new(None),
        }))
    }

    // --- Authentication & Connection ---

    pub fn test_connection(
        &self,
        config: ServerConfig,
        password: String,
    ) -> Result<ServerPingInfo, NaviError> {
        let temp_client = SubsonicClient::new(&config, &password)?;
        self.tokio_rt.block_on(temp_client.ping())
    }

    pub fn connect_and_save(
        &self,
        config: ServerConfig,
        password: String,
    ) -> Result<ServerPingInfo, NaviError> {
        let new_client = SubsonicClient::new(&config, &password)?;
        let ping = self.tokio_rt.block_on(new_client.ping())?;
        self.db.save_server_config(&config)?;
        *self.client.write() = Some(new_client.clone());
        self.transfers.set_client(Some(new_client));
        Ok(ping)
    }

    pub fn restore_session(&self, password: String) -> Result<bool, NaviError> {
        let Some(cfg) = self.db.load_server_config()? else {
            return Ok(false);
        };
        let new_client = SubsonicClient::new(&cfg, &password)?;
        *self.client.write() = Some(new_client.clone());
        self.transfers.set_client(Some(new_client));
        Ok(true)
    }

    pub fn logout(&self) -> Result<(), NaviError> {
        *self.client.write() = None;
        self.transfers.set_client(None);
        self.db.clear_server_config()?;
        Ok(())
    }

    pub fn get_saved_server_config(&self) -> Result<Option<ServerConfig>, NaviError> {
        self.db.load_server_config()
    }

    pub fn ping_active(&self) -> Result<ServerPingInfo, NaviError> {
        let cli = self.require_client()?;
        self.tokio_rt.block_on(cli.ping())
    }

    pub fn set_connectivity(&self, is_online: bool, is_wifi: bool) {
        self.transfers.set_connectivity(is_online, is_wifi);
    }

    pub fn is_effectively_online(&self) -> bool {
        self.transfers.can_transfer_now() && self.client.read().is_some()
    }

    // --- Library & Catalog (with automatic offline fallback!) ---

    pub fn get_artists(&self) -> Result<Vec<Artist>, NaviError> {
        if self.is_effectively_online() {
            if let Ok(cli) = self.require_client() {
                if let Ok(artists) = self.tokio_rt.block_on(cli.get_artists()) {
                    let _ = self.db.upsert_artists(&artists);
                    return Ok(artists);
                }
            }
        }
        self.db.list_cached_artists()
    }

    pub fn get_artist_detail(&self, artist_id: String) -> Result<ArtistDetail, NaviError> {
        let cli = self.require_client()?;
        let detail = self.tokio_rt.block_on(cli.get_artist(&artist_id))?;
        let _ = self.db.upsert_albums(&detail.albums);
        Ok(detail)
    }

    pub fn get_album_list(
        &self,
        list_type: AlbumListType,
        size: u32,
        offset: u32,
        genre: Option<String>,
    ) -> Result<Vec<Album>, NaviError> {
        if self.is_effectively_online() {
            if let Ok(cli) = self.require_client() {
                if let Ok(albums) = self.tokio_rt.block_on(cli.get_album_list2(
                    list_type,
                    size,
                    offset,
                    genre.as_deref(),
                )) {
                    let _ = self.db.upsert_albums(&albums);
                    return Ok(albums);
                }
            }
        }
        self.db.list_cached_albums(size)
    }

    pub fn get_album_detail(&self, album_id: String) -> Result<AlbumDetail, NaviError> {
        let cli = self.require_client()?;
        let detail = self.tokio_rt.block_on(cli.get_album(&album_id))?;
        let _ = self.db.upsert_tracks(&detail.songs);
        Ok(detail)
    }

    pub fn get_songs(&self, size: u32) -> Result<Vec<Track>, NaviError> {
        if !self.is_effectively_online() {
            return self.db.list_offline_playable_tracks();
        }
        let cli = self.require_client()?;
        match self.tokio_rt.block_on(cli.search3("", 0, 0, size)) {
            Ok(sr) if !sr.songs.is_empty() => {
                let _ = self.db.upsert_tracks(&sr.songs);
                Ok(sr.songs)
            }
            _ => {
                let rnd = self.tokio_rt.block_on(cli.get_random_songs(size, None))?;
                let _ = self.db.upsert_tracks(&rnd);
                Ok(rnd)
            }
        }
    }

    pub fn get_random_songs(&self, size: u32, genre: Option<String>) -> Result<Vec<Track>, NaviError> {
        if !self.is_effectively_online() {
            return self.db.list_offline_playable_tracks();
        }
        let cli = self.require_client()?;
        let songs = self
            .tokio_rt
            .block_on(cli.get_random_songs(size, genre.as_deref()))?;
        let _ = self.db.upsert_tracks(&songs);
        Ok(songs)
    }

    pub fn get_playlists(&self) -> Result<Vec<PlaylistSummary>, NaviError> {
        if self.is_effectively_online() {
            if let Ok(cli) = self.require_client() {
                if let Ok(pls) = self.tokio_rt.block_on(cli.get_playlists()) {
                    let _ = self.db.upsert_playlists(&pls);
                    return Ok(pls);
                }
            }
        }
        self.db.list_cached_playlists()
    }

    pub fn get_playlist_detail(&self, playlist_id: String) -> Result<PlaylistDetail, NaviError> {
        let cli = self.require_client()?;
        let detail = self.tokio_rt.block_on(cli.get_playlist(&playlist_id))?;
        let _ = self.db.upsert_tracks(&detail.songs);
        Ok(detail)
    }

    pub fn create_playlist(
        &self,
        name: String,
        song_ids: Vec<String>,
    ) -> Result<Option<PlaylistDetail>, NaviError> {
        let cli = self.require_client()?;
        self.tokio_rt.block_on(cli.create_playlist(&name, &song_ids))
    }

    pub fn update_playlist(
        &self,
        playlist_id: String,
        name: Option<String>,
        comment: Option<String>,
        song_ids_to_add: Vec<String>,
        song_indexes_to_remove: Vec<u32>,
    ) -> Result<(), NaviError> {
        let cli = self.require_client()?;
        self.tokio_rt.block_on(cli.update_playlist(
            &playlist_id,
            name.as_deref(),
            comment.as_deref(),
            &song_ids_to_add,
            &song_indexes_to_remove,
        ))
    }

    pub fn delete_playlist(&self, playlist_id: String) -> Result<(), NaviError> {
        let cli = self.require_client()?;
        self.tokio_rt.block_on(cli.delete_playlist(&playlist_id))
    }

    pub fn search(&self, query: String) -> Result<SearchResults, NaviError> {
        let _ = self.db.add_recent_search(&query);
        if !self.is_effectively_online() {
            let q = query.to_lowercase();
            let offline_songs: Vec<Track> = self
                .db
                .list_offline_playable_tracks()?
                .into_iter()
                .filter(|t| {
                    t.title.to_lowercase().contains(&q)
                        || t.artist.to_lowercase().contains(&q)
                        || t.album.to_lowercase().contains(&q)
                })
                .collect();
            return Ok(SearchResults {
                artists: vec![],
                albums: vec![],
                songs: offline_songs,
            });
        }
        let cli = self.require_client()?;
        let res = self.tokio_rt.block_on(cli.search3(&query, 20, 30, 50))?;
        let _ = self.db.upsert_tracks(&res.songs);
        let _ = self.db.upsert_albums(&res.albums);
        let _ = self.db.upsert_artists(&res.artists);
        Ok(res)
    }

    pub fn get_recent_searches(&self) -> Result<Vec<String>, NaviError> {
        self.db.list_recent_searches(12)
    }

    pub fn remove_recent_search(&self, query: String) -> Result<(), NaviError> {
        self.db.remove_recent_search(&query)
    }

    pub fn clear_recent_searches(&self) -> Result<(), NaviError> {
        self.db.clear_recent_searches()
    }

    pub fn get_starred(&self) -> Result<StarredItems, NaviError> {
        if !self.is_effectively_online() {
            let songs: Vec<Track> = self
                .db
                .list_offline_playable_tracks()?
                .into_iter()
                .filter(|t| t.starred)
                .collect();
            return Ok(StarredItems {
                artists: vec![],
                albums: vec![],
                songs,
            });
        }
        let cli = self.require_client()?;
        let st = self.tokio_rt.block_on(cli.get_starred2())?;
        let _ = self.db.upsert_tracks(&st.songs);
        Ok(st)
    }

    pub fn set_track_starred(&self, track_id: String, starred: bool) -> Result<(), NaviError> {
        let cli = self.require_client()?;
        self.tokio_rt
            .block_on(cli.set_starred(Some(&track_id), None, None, starred))?;
        if let Some(mut t) = self.db.get_cached_track(&track_id)? {
            t.starred = starred;
            let _ = self.db.upsert_tracks(&[t]);
        }
        Ok(())
    }

    pub fn get_genres(&self) -> Result<Vec<GenreItem>, NaviError> {
        if !self.is_effectively_online() {
            return Ok(vec![]);
        }
        let cli = self.require_client()?;
        self.tokio_rt.block_on(cli.get_genres())
    }

    pub fn get_lyrics(&self, track: Track) -> Result<Option<TrackLyrics>, NaviError> {
        if !self.is_effectively_online() {
            return Ok(None);
        }
        let cli = self.require_client()?;
        self.tokio_rt
            .block_on(cli.get_lyrics(&track.id, &track.artist, &track.title))
    }

    pub fn scrobble(&self, track_id: String, submission: bool) -> Result<(), NaviError> {
        if !self.is_effectively_online() {
            return Ok(());
        }
        let cli = self.require_client()?;
        let now = Some(crate::db::now_epoch_ms());
        self.tokio_rt.block_on(cli.scrobble(&track_id, submission, now))
    }

    pub fn record_play(&self, track: Track) -> Result<(), NaviError> {
        self.db.record_play_history(&track)
    }

    pub fn get_play_history(&self, limit: u32) -> Result<Vec<Track>, NaviError> {
        self.db.list_play_history(limit)
    }

    pub fn get_cover_url(&self, cover_id: String, size_px: u32) -> Result<String, NaviError> {
        let key = format!(
            "{}_{}",
            crate::cache::sanitize_filename(&cover_id),
            size_px
        );
        if let Some(local) = self.db.get_cover_cache_path(&key)? {
            return Ok(format!("file://{local}"));
        }
        let cli = self.require_client()?;
        cli.cover_art_url(&cover_id, size_px)
    }

    pub fn get_cover_cached_file(
        &self,
        cover_id: String,
        size_px: u32,
    ) -> Result<Option<String>, NaviError> {
        let key = format!(
            "{}_{}",
            crate::cache::sanitize_filename(&cover_id),
            size_px
        );
        if let Some(local) = self.db.get_cover_cache_path(&key)? {
            return Ok(Some(local));
        }
        if !self.is_effectively_online() {
            return Ok(None);
        }
        let cli = self.require_client()?;
        let path = self
            .tokio_rt
            .block_on(self.transfers.ensure_cover_cached(&cli, &cover_id, size_px))?;
        Ok(Some(path.to_string_lossy().to_string()))
    }

    // --- Playback Resolution, Progressive Cache & 3-Track Prefetch ---

    /// Resolves the optimal playback URI for a track:
    /// 1. Offline manual download if present on disk (`OfflineDownload`)
    /// 2. Prefetched/cached file if present in LRU disk cache (`DiskCache`)
    /// 3. Loopback progressive cache stream `http://127.0.0.1:<port>/stream/<id>` (`RemoteStream`),
    ///    which streams immediately while caching to disk so mid-track network drops do not interrupt playback!
    pub fn resolve_playback_source(&self, track: Track) -> Result<PlaybackSourceKind, NaviError> {
        let _ = self.db.upsert_tracks(std::slice::from_ref(&track));

        if let Some(dl_path) = self.db.get_completed_download_path(&track.id)? {
            return Ok(PlaybackSourceKind::OfflineDownload { path: dl_path });
        }
        if let Some(cache_path) = self.db.touch_audio_cache_entry(&track.id)? {
            return Ok(PlaybackSourceKind::DiskCache { path: cache_path });
        }
        if !self.is_effectively_online() {
            return Err(NaviError::OfflineBlocked(
                "Track is not cached offline".into(),
            ));
        }

        let port = self.tokio_rt.block_on(self.transfers.ensure_loopback_proxy())?;
        let loopback_url = format!("http://127.0.0.1:{port}/stream/{}", track.id);
        let cache_target = self
            .cache
            .target_cache_file_path(&track.id, track.suffix.as_deref().unwrap_or("flac"))
            .to_string_lossy()
            .to_string();

        Ok(PlaybackSourceKind::RemoteStream {
            url: loopback_url,
            cache_target_path: cache_target,
        })
    }

    pub fn notify_queue_state(
        &self,
        effective_tracks: Vec<Track>,
        current_index: Option<u32>,
        repeat_mode: RepeatMode,
    ) {
        self.transfers.update_playback_queue(
            &effective_tracks,
            current_index.map(|i| i as usize),
            repeat_mode,
        );
    }

    pub fn is_track_available_offline(&self, track_id: String) -> bool {
        self.cache
            .resolve_local_audio(&track_id)
            .ok()
            .flatten()
            .is_some()
    }

    pub fn list_offline_tracks(&self) -> Result<Vec<Track>, NaviError> {
        self.db.list_offline_playable_tracks()
    }

    // --- Equalizer API ---

    pub fn get_eq_settings(&self) -> Result<EqSettings, NaviError> {
        self.db.load_eq_settings()
    }

    pub fn update_eq_settings(&self, settings: EqSettings) -> Result<(), NaviError> {
        self.eq_handle.update_settings(&settings);
        self.db.save_eq_settings(&settings)
    }

    pub fn get_eq_presets(&self) -> Result<Vec<EqPreset>, NaviError> {
        self.db.list_eq_presets()
    }

    pub fn save_custom_eq_preset(&self, preset: EqPreset) -> Result<(), NaviError> {
        self.db.save_custom_eq_preset(&preset)
    }

    pub fn delete_custom_eq_preset(&self, preset_id: String) -> Result<(), NaviError> {
        self.db.delete_custom_eq_preset(&preset_id)
    }

    // --- Offline Downloads API ---

    pub fn enqueue_download_tracks(
        &self,
        tracks: Vec<Track>,
        group_name: Option<String>,
    ) -> Result<(), NaviError> {
        self.transfers.enqueue_tracks(&tracks, group_name.as_deref())
    }

    pub fn pause_download(&self, track_id: String) -> Result<(), NaviError> {
        self.transfers.pause_download(&track_id)
    }

    pub fn resume_download(&self, track_id: String) -> Result<(), NaviError> {
        self.transfers.resume_download(&track_id)
    }

    pub fn cancel_download(&self, track_id: String) -> Result<(), NaviError> {
        self.transfers.cancel_download(&track_id)
    }

    pub fn delete_offline_download(&self, track_id: String) -> Result<(), NaviError> {
        self.transfers.delete_offline_download(&track_id)
    }

    pub fn list_downloads(&self) -> Result<Vec<DownloadItem>, NaviError> {
        self.db.list_downloads()
    }

    // --- Settings & Storage ---

    pub fn get_app_settings(&self) -> Result<AppSettings, NaviError> {
        self.db.load_app_settings()
    }

    pub fn save_app_settings(&self, settings: AppSettings) -> Result<(), NaviError> {
        if !settings.download_dir.trim().is_empty() {
            self.transfers
                .set_downloads_dir(PathBuf::from(&settings.download_dir))?;
        }
        self.cache
            .set_max_bytes(settings.cache_limit_mb.saturating_mul(1024 * 1024))?;
        self.db.save_app_settings(&settings)
    }

    pub fn get_storage_stats(&self) -> Result<StorageStats, NaviError> {
        let limit = self.cache.max_bytes();
        self.db.storage_stats(limit)
    }

    pub fn clear_temporary_cache(&self) -> Result<u64, NaviError> {
        self.cache.clear_cache_preserving_downloads_and_in_use()
    }

    pub fn get_ui_strings(&self, lang: AppLanguage) -> UiStrings {
        get_ui_strings(lang)
    }

    // --- Wishlist ("Desiderati") ---

    pub fn add_wishlist_item(
        &self,
        title: String,
        artist: String,
        item_kind: String,
        notes: String,
    ) -> Result<i64, NaviError> {
        WishlistService::new(self.db.clone()).add_item(&title, &artist, &item_kind, &notes)
    }

    pub fn remove_wishlist_item(&self, id: i64) -> Result<(), NaviError> {
        WishlistService::new(self.db.clone()).remove_item(id)
    }

    pub fn list_wishlist(&self) -> Result<Vec<WishlistItem>, NaviError> {
        WishlistService::new(self.db.clone()).list_items()
    }

    pub fn refresh_wishlist_availability(&self) -> Result<Vec<WishlistItem>, NaviError> {
        if !self.is_effectively_online() {
            return self.db.list_wishlist();
        }
        let cli = self.require_client()?;
        let svc = WishlistService::new(self.db.clone());
        self.tokio_rt.block_on(svc.check_availability(&cli))
    }

    // --- Online Bridge Search & Async VPS Download (`spotdl` + Navidrome `startScan`) ---

    pub fn search_online(&self, query: String, limit: u32) -> Result<Vec<OnlineTrack>, NaviError> {
        if !self.is_effectively_online() {
            return Err(NaviError::OfflineBlocked(
                "Ricerca online non disponibile in modalità offline".into(),
            ));
        }
        let cli = self.require_client()?;
        let bridge = BridgeClient::from_subsonic(&cli);
        self.tokio_rt.block_on(bridge.search(&query, limit))
    }

    pub fn enqueue_online_download(
        &self,
        track: OnlineTrack,
    ) -> Result<BridgeDownloadJob, NaviError> {
        if !self.is_effectively_online() {
            return Err(NaviError::OfflineBlocked(
                "Download online non disponibile in modalità offline".into(),
            ));
        }
        let cli = self.require_client()?;
        let bridge = BridgeClient::from_subsonic(&cli);
        self.tokio_rt.block_on(bridge.enqueue_download(&track))
    }

    pub fn get_online_download_status(
        &self,
        job_id: String,
    ) -> Result<BridgeDownloadJob, NaviError> {
        if !self.is_effectively_online() {
            return Err(NaviError::OfflineBlocked(
                "Controllo stato non disponibile in modalità offline".into(),
            ));
        }
        let cli = self.require_client()?;
        let bridge = BridgeClient::from_subsonic(&cli);
        self.tokio_rt.block_on(bridge.get_job_status(&job_id))
    }

    pub fn get_song_by_id(&self, song_id: String) -> Result<Track, NaviError> {
        let cli = self.require_client()?;
        let track = self.tokio_rt.block_on(cli.get_song(&song_id))?;
        let _ = self.db.upsert_tracks(std::slice::from_ref(&track));
        Ok(track)
    }
}

/// Rust-only direct accessors for `app-windows` (zero FFI wrapper overhead).
impl NaviCoreRuntime {
    pub fn eq_handle(&self) -> SharedEqualizerHandle {
        self.eq_handle.clone()
    }

    pub fn cache_manager(&self) -> &DiskCacheManager {
        &self.cache
    }

    pub fn transfer_engine(&self) -> &TransferEngine {
        &self.transfers
    }

    pub fn database(&self) -> &NaviDatabase {
        &self.db
    }

    pub fn tokio_handle(&self) -> &tokio::runtime::Handle {
        self.tokio_rt.handle()
    }

    pub fn fetch_external_image_bytes(&self, image_url: &str) -> NaviResult<Vec<u8>> {
        let trimmed = image_url.trim();
        if trimmed.is_empty() {
            return Err(NaviError::InvalidUrl("Empty image URL".into()));
        }
        let cli = self.require_client()?;
        let http = cli.api_http_client().clone();
        let url_owned = trimmed.to_string();
        self.tokio_rt.block_on(async move {
            let resp = http
                .get(&url_owned)
                .send()
                .await
                .map_err(NaviError::from_reqwest)?;
            if !resp.status().is_success() {
                return Err(NaviError::Network(format!(
                    "External cover HTTP {}",
                    resp.status()
                )));
            }
            let bytes = resp.bytes().await.map_err(NaviError::from_reqwest)?;
            Ok(bytes.to_vec())
        })
    }

    fn require_client(&self) -> NaviResult<SubsonicClient> {
        self.client
            .read()
            .clone()
            .ok_or_else(|| NaviError::AuthFailed("Server not configured".into()))
    }
}

// ============================================================================
// Direct Zero-Copy JNI AudioProcessor Entrypoints for Android Media3/ExoPlayer
// ============================================================================

#[no_mangle]
pub extern "system" fn Java_com_musicflow_navidrome_player_NaviRustEq_nativeConfigureStream(
    _env: JNIEnv,
    _class: JClass,
    sample_rate: jint,
) {
    if sample_rate > 0 {
        global_eq_engine().lock().configure_stream(sample_rate as u32);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_musicflow_navidrome_player_NaviRustEq_nativeResetState(
    _env: JNIEnv,
    _class: JClass,
) {
    global_eq_engine().lock().reset_state();
}

#[no_mangle]
pub extern "system" fn Java_com_musicflow_navidrome_player_NaviRustEq_nativeProcessDirectPcm16(
    env: JNIEnv,
    _class: JClass,
    direct_buf: JObject,
    offset_bytes: jint,
    len_bytes: jint,
    channels: jint,
) {
    if len_bytes <= 0 || channels <= 0 {
        return;
    }
    let jbuf = jni::objects::JByteBuffer::from(direct_buf);
    let Ok(base_ptr) = env.get_direct_buffer_address(&jbuf) else {
        return;
    };
    let Ok(cap) = env.get_direct_buffer_capacity(&jbuf) else {
        return;
    };
    let off = (offset_bytes.max(0)) as usize;
    let len = (len_bytes.max(0)) as usize;
    if off.saturating_add(len) > cap || len < 2 {
        return;
    }
    // Safety: Media3 AudioProcessor allocates a direct ByteBuffer with native alignment (>=2 bytes for PCM_16BIT).
    unsafe {
        let byte_ptr = base_ptr.add(off);
        if (byte_ptr as usize) % std::mem::align_of::<i16>() == 0 {
            let sample_count = len / 2;
            let slice = std::slice::from_raw_parts_mut(byte_ptr as *mut i16, sample_count);
            global_eq_engine()
                .lock()
                .process_interleaved_i16(slice, channels as usize);
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_musicflow_navidrome_player_NaviRustEq_nativeProcessDirectPcmFloat(
    env: JNIEnv,
    _class: JClass,
    direct_buf: JObject,
    offset_bytes: jint,
    len_bytes: jint,
    channels: jint,
) {
    if len_bytes <= 0 || channels <= 0 {
        return;
    }
    let jbuf = jni::objects::JByteBuffer::from(direct_buf);
    let Ok(base_ptr) = env.get_direct_buffer_address(&jbuf) else {
        return;
    };
    let Ok(cap) = env.get_direct_buffer_capacity(&jbuf) else {
        return;
    };
    let off = (offset_bytes.max(0)) as usize;
    let len = (len_bytes.max(0)) as usize;
    if off.saturating_add(len) > cap || len < 4 {
        return;
    }
    unsafe {
        let byte_ptr = base_ptr.add(off);
        if (byte_ptr as usize) % std::mem::align_of::<f32>() == 0 {
            let sample_count = len / 4;
            let slice = std::slice::from_raw_parts_mut(byte_ptr as *mut f32, sample_count);
            global_eq_engine()
                .lock()
                .process_interleaved_f32(slice, channels as usize);
        }
    }
}
