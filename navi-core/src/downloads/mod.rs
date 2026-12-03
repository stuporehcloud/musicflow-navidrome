use crate::cache::{sanitize_filename, DiskCacheManager, ProgressiveStreamHandle};
use crate::db::NaviDatabase;
use crate::error::{NaviError, NaviResult};
use crate::models::{AudioQualityPreset, DownloadItem, DownloadStatus, RepeatMode, Track};
use crate::prefetch::compute_prefetch_plan;
use crate::subsonic::SubsonicClient;
use futures_util::StreamExt;
use parking_lot::{Mutex, RwLock};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Notify;
use tokio::task::AbortHandle;

#[derive(Clone, Copy, Debug)]
pub struct ConnectivityState {
    pub is_online: bool,
    pub is_wifi: bool,
}

impl Default for ConnectivityState {
    fn default() -> Self {
        Self {
            is_online: true,
            is_wifi: true,
        }
    }
}

#[derive(Clone, Default)]
struct PrefetchQueueState {
    effective_queue: Vec<String>,
    track_lookup: HashMap<String, Track>,
    current_index: Option<usize>,
    repeat_mode: Option<RepeatMode>,
}

/// Event-driven coordinator for manual offline downloads, 3-track sliding-window prefetching,
/// and progressive current-track caching. Zero busy-polling when idle or offline.
#[derive(Clone)]
pub struct TransferEngine {
    db: NaviDatabase,
    cache: DiskCacheManager,
    client: Arc<RwLock<Option<SubsonicClient>>>,
    connectivity: Arc<RwLock<ConnectivityState>>,
    downloads_dir: Arc<RwLock<PathBuf>>,
    download_wake: Arc<Notify>,
    prefetch_wake: Arc<Notify>,
    active_download_cancels: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    prefetch_state: Arc<Mutex<PrefetchQueueState>>,
    in_flight_prefetch: Arc<Mutex<HashMap<String, AbortHandle>>>,
    loopback_port: Arc<RwLock<Option<u16>>>,
    runtime_handle: tokio::runtime::Handle,
}

impl TransferEngine {
    pub fn new(
        db: NaviDatabase,
        cache: DiskCacheManager,
        default_downloads_dir: PathBuf,
        runtime_handle: tokio::runtime::Handle,
    ) -> NaviResult<Self> {
        fs::create_dir_all(&default_downloads_dir)?;
        let engine = Self {
            db,
            cache,
            client: Arc::new(RwLock::new(None)),
            connectivity: Arc::new(RwLock::new(ConnectivityState::default())),
            downloads_dir: Arc::new(RwLock::new(default_downloads_dir)),
            download_wake: Arc::new(Notify::new()),
            prefetch_wake: Arc::new(Notify::new()),
            active_download_cancels: Arc::new(Mutex::new(HashMap::new())),
            prefetch_state: Arc::new(Mutex::new(PrefetchQueueState::default())),
            in_flight_prefetch: Arc::new(Mutex::new(HashMap::new())),
            loopback_port: Arc::new(RwLock::new(None)),
            runtime_handle: runtime_handle.clone(),
        };

        engine.spawn_download_worker();
        engine.spawn_prefetch_coordinator();
        Ok(engine)
    }

    pub fn set_client(&self, client: Option<SubsonicClient>) {
        *self.client.write() = client;
        self.download_wake.notify_one();
        self.prefetch_wake.notify_one();
    }

    pub fn set_downloads_dir(&self, dir: PathBuf) -> NaviResult<()> {
        fs::create_dir_all(&dir)?;
        *self.downloads_dir.write() = dir;
        Ok(())
    }

    pub fn downloads_dir(&self) -> PathBuf {
        self.downloads_dir.read().clone()
    }

    pub fn connectivity(&self) -> ConnectivityState {
        *self.connectivity.read()
    }

    /// Updates network connectivity state; wakes sleeping download & prefetch tasks immediately on reconnect.
    pub fn set_connectivity(&self, is_online: bool, is_wifi: bool) {
        {
            let mut st = self.connectivity.write();
            st.is_online = is_online;
            st.is_wifi = is_wifi;
        }
        if is_online {
            self.download_wake.notify_one();
            self.prefetch_wake.notify_one();
        }
    }

    pub fn can_transfer_now(&self) -> bool {
        let conn = *self.connectivity.read();
        if !conn.is_online {
            return false;
        }
        let wifi_only = self
            .db
            .load_app_settings()
            .map(|s| s.wifi_only)
            .unwrap_or(false);
        if wifi_only && !conn.is_wifi {
            return false;
        }
        true
    }

    // --- Manual Offline Download API ---

    pub fn enqueue_tracks(&self, tracks: &[Track], group_name: Option<&str>) -> NaviResult<()> {
        self.db.upsert_tracks(tracks)?;
        for t in tracks {
            self.db.enqueue_download(t, group_name)?;
        }
        self.download_wake.notify_one();
        Ok(())
    }

    pub fn pause_download(&self, track_id: &str) -> NaviResult<()> {
        if let Some(flag) = self.active_download_cancels.lock().get(track_id) {
            flag.store(true, Ordering::SeqCst);
        }
        self.db.set_download_status(track_id, DownloadStatus::Paused)?;
        Ok(())
    }

    pub fn resume_download(&self, track_id: &str) -> NaviResult<()> {
        self.db.set_download_status(track_id, DownloadStatus::Queued)?;
        self.download_wake.notify_one();
        Ok(())
    }

    pub fn cancel_download(&self, track_id: &str) -> NaviResult<()> {
        if let Some(flag) = self.active_download_cancels.lock().get(track_id) {
            flag.store(true, Ordering::SeqCst);
        }
        let part = self.part_download_path(track_id);
        if part.exists() {
            let _ = fs::remove_file(part);
        }
        let _ = self.db.remove_download_record(track_id)?;
        Ok(())
    }

    pub fn delete_offline_download(&self, track_id: &str) -> NaviResult<()> {
        if let Some(flag) = self.active_download_cancels.lock().get(track_id) {
            flag.store(true, Ordering::SeqCst);
        }
        if let Some(local_path) = self.db.remove_download_record(track_id)? {
            let p = Path::new(&local_path);
            if p.exists() {
                let _ = fs::remove_file(p);
            }
        }
        let part = self.part_download_path(track_id);
        if part.exists() {
            let _ = fs::remove_file(part);
        }
        Ok(())
    }

    fn part_download_path(&self, track_id: &str) -> PathBuf {
        let dir = self.downloads_dir.read().clone();
        dir.join(format!("{}.part", sanitize_filename(track_id)))
    }

    fn final_download_path(&self, track: &Track, original: bool, quality: AudioQualityPreset) -> PathBuf {
        let dir = self.downloads_dir.read().clone();
        let ext = if original {
            track.suffix.as_deref().unwrap_or("flac")
        } else {
            match quality {
                AudioQualityPreset::LosslessOriginal => track.suffix.as_deref().unwrap_or("flac"),
                AudioQualityPreset::High320 | AudioQualityPreset::Auto192 => "mp3",
            }
        };
        let safe_artist = sanitize_filename(&track.artist);
        let safe_title = sanitize_filename(&track.title);
        let safe_id = sanitize_filename(&track.id);
        dir.join(format!("{safe_artist}_{safe_title}_{safe_id}.{ext}"))
    }

    fn spawn_download_worker(&self) {
        let this = self.clone();
        self.runtime_handle.spawn(async move {
            loop {
                if !this.can_transfer_now() || this.client.read().is_none() {
                    this.download_wake.notified().await;
                    continue;
                }

                let next_opt = this.db.next_queued_download().ok().flatten();
                let Some(item) = next_opt else {
                    this.download_wake.notified().await;
                    continue;
                };

                this.execute_single_download(item).await;
            }
        });
    }

    async fn execute_single_download(&self, item: DownloadItem) {
        let cancel_flag = Arc::new(AtomicBool::new(false));
        self.active_download_cancels
            .lock()
            .insert(item.track_id.clone(), cancel_flag.clone());

        let settings = self.db.load_app_settings().unwrap_or_default();
        let part_path = self.part_download_path(&item.track_id);
        let final_path = self.final_download_path(
            &item.track,
            settings.download_original_file,
            settings.download_quality,
        );

        let backoffs = [500u64, 1500, 3500];
        let max_retries = 3u32;
        let mut attempt = 0u32;

        loop {
            if cancel_flag.load(Ordering::SeqCst) {
                break;
            }
            if !self.can_transfer_now() {
                // Network dropped or switched off Wi-Fi: leave as Queued without burning retries!
                let _ = self.db.set_download_status(&item.track_id, DownloadStatus::Queued);
                break;
            }
            let Some(client) = self.client.read().clone() else {
                break;
            };

            let existing_offset = fs::metadata(&part_path).map(|m| m.len()).unwrap_or(0);
            let _ = self.db.update_download_progress(
                &item.track_id,
                DownloadStatus::Downloading,
                existing_offset,
                item.total_bytes,
                None,
                None,
                attempt,
            );

            match self
                .stream_into_part_file(
                    &client,
                    &item.track,
                    settings.download_original_file,
                    settings.download_quality,
                    &part_path,
                    existing_offset,
                    &cancel_flag,
                )
                .await
            {
                Ok(final_bytes) => {
                    if final_path.exists() {
                        let _ = fs::remove_file(&final_path);
                    }
                    if let Err(e) = fs::rename(&part_path, &final_path) {
                        let _ = self.db.update_download_progress(
                            &item.track_id,
                            DownloadStatus::Failed,
                            0,
                            item.total_bytes,
                            None,
                            Some(&e.to_string()),
                            attempt,
                        );
                    } else {
                        let path_s = final_path.to_string_lossy().to_string();
                        let _ = self.db.update_download_progress(
                            &item.track_id,
                            DownloadStatus::Completed,
                            final_bytes,
                            final_bytes,
                            Some(&path_s),
                            None,
                            attempt,
                        );
                        // Also cache cover art locally for offline display
                        if let Some(ref cov_id) = item.track.cover_art {
                            let _ = self.ensure_cover_cached(&client, cov_id, 512).await;
                        }
                    }
                    break;
                }
                Err(NaviError::Cancelled) => {
                    // Status was already updated by pause_download or cancel_download
                    break;
                }
                Err(err) => {
                    if !self.can_transfer_now() {
                        let _ = self.db.set_download_status(&item.track_id, DownloadStatus::Queued);
                        break;
                    }
                    attempt += 1;
                    if attempt > max_retries {
                        let _ = self.db.update_download_progress(
                            &item.track_id,
                            DownloadStatus::Failed,
                            existing_offset,
                            item.total_bytes,
                            None,
                            Some(&err.to_string()),
                            attempt,
                        );
                        break;
                    }
                    let wait_ms = backoffs
                        .get((attempt - 1) as usize)
                        .copied()
                        .unwrap_or(4000);
                    tokio::time::sleep(Duration::from_millis(wait_ms)).await;
                }
            }
        }

        self.active_download_cancels.lock().remove(&item.track_id);
    }

    #[allow(clippy::too_many_arguments)]
    async fn stream_into_part_file(
        &self,
        client: &SubsonicClient,
        track: &Track,
        original: bool,
        quality: AudioQualityPreset,
        part_path: &Path,
        resume_offset: u64,
        cancel_flag: &AtomicBool,
    ) -> NaviResult<u64> {
        let url = if original {
            client.download_url(&track.id)?
        } else {
            client.stream_url(&track.id, quality)?
        };

        let mut req = client.stream_http_client().get(&url);
        if resume_offset > 0 {
            req = req.header(reqwest::header::RANGE, format!("bytes={resume_offset}-"));
        }

        let resp = req.send().await.map_err(NaviError::from_reqwest)?;
        let status = resp.status();
        if !status.is_success() {
            return Err(NaviError::Network(format!("Download HTTP {status}")));
        }

        let is_partial = status == reqwest::StatusCode::PARTIAL_CONTENT && resume_offset > 0;
        let content_len = resp.content_length().unwrap_or(0);
        let mut written = if is_partial { resume_offset } else { 0 };
        let total = if content_len > 0 {
            written + content_len
        } else {
            track.size_bytes.unwrap_or(0)
        };

        let mut file = if is_partial {
            OpenOptions::new().create(true).append(true).open(part_path)?
        } else {
            OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(part_path)?
        };

        let mut stream = resp.bytes_stream();
        let mut last_db_report = written;

        while let Some(chunk_res) = stream.next().await {
            if cancel_flag.load(Ordering::SeqCst) {
                return Err(NaviError::Cancelled);
            }
            let chunk = chunk_res.map_err(NaviError::from_reqwest)?;
            file.write_all(&chunk)?;
            written += chunk.len() as u64;

            if written.saturating_sub(last_db_report) >= 64 * 1024 {
                last_db_report = written;
                let _ = self.db.update_download_progress(
                    &track.id,
                    DownloadStatus::Downloading,
                    written,
                    total,
                    None,
                    None,
                    0,
                );
            }
        }
        file.flush()?;
        Ok(written)
    }

    pub async fn ensure_cover_cached(
        &self,
        client: &SubsonicClient,
        cover_id: &str,
        size_px: u32,
    ) -> NaviResult<PathBuf> {
        let key = format!("{}_{}", sanitize_filename(cover_id), size_px);
        if let Some(existing) = self.db.get_cover_cache_path(&key)? {
            return Ok(PathBuf::from(existing));
        }
        let bytes = client.fetch_cover_art_bytes(cover_id, size_px).await?;
        let path = self.cache.cover_cache_dir().join(format!("{key}.jpg"));
        fs::write(&path, &bytes)?;
        let path_s = path.to_string_lossy().to_string();
        self.db
            .upsert_cover_cache(&key, &path_s, bytes.len() as u64)?;
        Ok(path)
    }

    // --- 3-Track Sliding Window Prefetch Coordinator ---

    /// Called whenever the playback queue, current track index, shuffle order, or repeat mode changes.
    /// Cancels obsolete in-flight prefetch tasks immediately and wakes the sequential priority prefetcher.
    pub fn update_playback_queue(
        &self,
        effective_tracks: &[Track],
        current_index: Option<usize>,
        repeat_mode: RepeatMode,
    ) {
        let queue_ids: Vec<String> = effective_tracks.iter().map(|t| t.id.clone()).collect();
        let local_set = self.cache.all_local_or_cached_ids().unwrap_or_default();

        // Pin current track + next 3 tracks so LRU eviction never removes them!
        let mut pinned = Vec::with_capacity(4);
        if let Some(idx) = current_index {
            if let Some(cur_t) = effective_tracks.get(idx) {
                pinned.push(cur_t.id.clone());
            }
        }

        let in_flight_ids: Vec<String> = self.in_flight_prefetch.lock().keys().cloned().collect();
        let plan = compute_prefetch_plan(
            &queue_ids,
            current_index,
            repeat_mode,
            &local_set,
            &in_flight_ids,
        );

        for id in &plan.desired_ordered {
            pinned.push(id.clone());
        }
        self.cache.set_pinned_tracks(pinned);

        // Cancel any obsolete prefetch tasks immediately
        {
            let mut active = self.in_flight_prefetch.lock();
            for obsolete_id in &plan.to_cancel {
                if let Some(abort_handle) = active.remove(obsolete_id) {
                    abort_handle.abort();
                }
            }
        }

        // Persist new queue snapshot for the coordinator
        {
            let mut st = self.prefetch_state.lock();
            st.effective_queue = queue_ids;
            st.track_lookup = effective_tracks
                .iter()
                .map(|t| (t.id.clone(), t.clone()))
                .collect();
            st.current_index = current_index;
            st.repeat_mode = Some(repeat_mode);
        }

        self.prefetch_wake.notify_one();
    }

    fn spawn_prefetch_coordinator(&self) {
        let this = self.clone();
        self.runtime_handle.spawn(async move {
            loop {
                let settings = this.db.load_app_settings().unwrap_or_default();
                if !settings.prefetch_enabled
                    || !this.can_transfer_now()
                    || this.client.read().is_none()
                {
                    this.prefetch_wake.notified().await;
                    continue;
                }

                let next_target: Option<Track> = {
                    let local_set = this.cache.all_local_or_cached_ids().unwrap_or_default();
                    let st = this.prefetch_state.lock();
                    if let Some(rm) = st.repeat_mode {
                        let plan = compute_prefetch_plan(
                            &st.effective_queue,
                            st.current_index,
                            rm,
                            &local_set,
                            &[],
                        );
                        // Pick strictly the FIRST (highest-priority) uncached track in the 3-track window!
                        plan.desired_ordered
                            .first()
                            .and_then(|id| st.track_lookup.get(id).cloned())
                    } else {
                        None
                    }
                };

                let Some(track) = next_target else {
                    this.prefetch_wake.notified().await;
                    continue;
                };

                let Some(client) = this.client.read().clone() else {
                    this.prefetch_wake.notified().await;
                    continue;
                };

                let track_id = track.id.clone();
                let cache_clone = this.cache.clone();
                let db_clone = this.db.clone();
                let quality = settings.stream_quality;

                let join_handle = tokio::spawn(async move {
                    let ext = match quality {
                        AudioQualityPreset::LosslessOriginal => {
                            track.suffix.as_deref().unwrap_or("flac")
                        }
                        AudioQualityPreset::High320 | AudioQualityPreset::Auto192 => "mp3",
                    };
                    let final_path = cache_clone.target_cache_file_path(&track.id, ext);
                    let part_path = final_path.with_extension("prefetch.part");

                    let url = match client.stream_url(&track.id, quality) {
                        Ok(u) => u,
                        Err(_) => return,
                    };
                    let Ok(resp) = client.stream_http_client().get(&url).send().await else {
                        return;
                    };
                    if !resp.status().is_success() {
                        return;
                    }
                    let Ok(mut f) = std::fs::File::create(&part_path) else {
                        return;
                    };
                    let mut stream = resp.bytes_stream();
                    while let Some(chunk_res) = stream.next().await {
                        match chunk_res {
                            Ok(bytes) => {
                                if f.write_all(&bytes).is_err() {
                                    let _ = fs::remove_file(&part_path);
                                    return;
                                }
                            }
                            Err(_) => {
                                let _ = fs::remove_file(&part_path);
                                return;
                            }
                        }
                    }
                    let _ = f.flush();
                    drop(f);
                    let _ = db_clone.upsert_tracks(std::slice::from_ref(&track));
                    let _ = cache_clone.commit_part_file(&track.id, &part_path, &final_path);
                });

                this.in_flight_prefetch
                    .lock()
                    .insert(track_id.clone(), join_handle.abort_handle());

                let res = join_handle.await;
                this.in_flight_prefetch.lock().remove(&track_id);

                if res.is_err() && !this.can_transfer_now() {
                    // Cancelled or network lost -> sleep cleanly without aggressive retry
                    this.prefetch_wake.notified().await;
                }
                // Loop immediately checks the 2nd and 3rd tracks in priority order!
            }
        });
    }

    // --- Progressive Stream-to-Cache for Current Track ---

    /// Starts streaming `track` into a progressive cache file at full network speed, returning
    /// a `ProgressiveStreamHandle` that can be read immediately by Symphonia (Windows) or served
    /// over `127.0.0.1` loopback HTTP to ExoPlayer (Android).
    pub fn open_progressive_stream(
        &self,
        track: &Track,
    ) -> NaviResult<Arc<ProgressiveStreamHandle>> {
        if !self.can_transfer_now() {
            return Err(NaviError::OfflineBlocked("Network unavailable".into()));
        }
        let client = self
            .client
            .read()
            .clone()
            .ok_or_else(|| NaviError::AuthFailed("Not connected".into()))?;

        if let Some(existing) = self.cache.get_progressive(&track.id) {
            return Ok(existing);
        }

        let settings = self.db.load_app_settings().unwrap_or_default();
        let ext = match settings.stream_quality {
            AudioQualityPreset::LosslessOriginal => track.suffix.as_deref().unwrap_or("flac"),
            AudioQualityPreset::High320 | AudioQualityPreset::Auto192 => "mp3",
        };
        let final_path = self.cache.target_cache_file_path(&track.id, ext);
        let part_path = final_path.with_extension("playing.part");

        self.cache.pin_track(&track.id);
        let handle = ProgressiveStreamHandle::create(
            part_path.clone(),
            final_path.clone(),
            track.size_bytes,
        )?;
        self.cache.register_progressive(&track.id, handle.clone());

        let url = client.stream_url(&track.id, settings.stream_quality)?;
        let http = client.stream_http_client().clone();
        let cache = self.cache.clone();
        let db = self.db.clone();
        let track_clone = track.clone();
        let handle_bg = handle.clone();

        self.runtime_handle.spawn(async move {
            let result: NaviResult<()> = async {
                let resp = http.get(&url).send().await.map_err(NaviError::from_reqwest)?;
                if !resp.status().is_success() {
                    return Err(NaviError::Network(format!("Stream HTTP {}", resp.status())));
                }
                let mut f = OpenOptions::new()
                    .create(true)
                    .write(true)
                    .truncate(true)
                    .open(&part_path)?;
                let mut written = 0u64;
                let mut stream = resp.bytes_stream();
                while let Some(item) = stream.next().await {
                    let chunk = item.map_err(NaviError::from_reqwest)?;
                    f.write_all(&chunk)?;
                    f.flush()?;
                    written += chunk.len() as u64;
                    handle_bg.notify_bytes_appended(written);
                }
                drop(f);
                let _ = db.upsert_tracks(std::slice::from_ref(&track_clone));
                let final_size = cache.commit_part_file(&track_clone.id, &part_path, &final_path)?;
                handle_bg.mark_completed(final_size);
                Ok(())
            }
            .await;

            if let Err(e) = result {
                // Note: even if network drops mid-way, mark_failed sets `completed = true` so
                // any bytes already written before the drop finish playing cleanly without hanging!
                handle_bg.mark_failed(e.to_string());
            }
            cache.unregister_progressive(&track_clone.id);
        });

        Ok(handle)
    }

    /// Lazily starts a lightweight `127.0.0.1` loopback HTTP proxy (used by Android Media3/ExoPlayer)
    /// so remote tracks stream progressively into `DiskCacheManager` while playing!
    pub async fn ensure_loopback_proxy(&self) -> NaviResult<u16> {
        if let Some(p) = *self.loopback_port.read() {
            return Ok(p);
        }
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        *self.loopback_port.write() = Some(port);

        let engine = self.clone();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let eng = engine.clone();
                tokio::spawn(async move {
                    let mut req_buf = [0u8; 2048];
                    let Ok(n) = socket.read(&mut req_buf).await else {
                        return;
                    };
                    if n == 0 {
                        return;
                    }
                    let req_str = String::from_utf8_lossy(&req_buf[..n]);
                    let first_line = req_str.lines().next().unwrap_or("");
                    // Expect: GET /stream/<track_id> HTTP/1.1
                    let path = first_line.split_whitespace().nth(1).unwrap_or("");
                    let Some(track_id) = path.strip_prefix("/stream/") else {
                        let _ = socket
                            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
                            .await;
                        return;
                    };

                    // Parse optional Range: bytes=START-
                    let mut start_offset = 0u64;
                    for line in req_str.lines() {
                        let lower = line.to_ascii_lowercase();
                        if let Some(rest) = lower.strip_prefix("range: bytes=") {
                            if let Some((start_s, _)) = rest.trim().split_once('-') {
                                if let Ok(v) = start_s.parse::<u64>() {
                                    start_offset = v;
                                }
                            }
                        }
                    }

                    // 1. Check local / cache first
                    if let Ok(Some(local_path)) = eng.cache.resolve_local_audio(track_id) {
                        if let Ok(bytes) = tokio::fs::read(&local_path).await {
                            let start = (start_offset as usize).min(bytes.len());
                            let slice = &bytes[start..];
                            let header = if start_offset > 0 {
                                format!(
                                    "HTTP/1.1 206 Partial Content\r\nAccept-Ranges: bytes\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                    start,
                                    bytes.len().saturating_sub(1),
                                    bytes.len(),
                                    slice.len()
                                )
                            } else {
                                format!(
                                    "HTTP/1.1 200 OK\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                    slice.len()
                                )
                            };
                            let _ = socket.write_all(header.as_bytes()).await;
                            let _ = socket.write_all(slice).await;
                            return;
                        }
                    }

                    // 2. Progressive stream-to-cache
                    let track_opt = eng.db.get_cached_track(track_id).ok().flatten();
                    let Some(track) = track_opt else {
                        let _ = socket
                            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
                            .await;
                        return;
                    };

                    let Ok(prog) = eng.open_progressive_stream(&track) else {
                        let _ = socket
                            .write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n")
                            .await;
                        return;
                    };

                    let _ = socket
                        .write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nConnection: close\r\n\r\n",
                        )
                        .await;

                    let Ok(mut reader) = prog.open_reader() else {
                        return;
                    };
                    if start_offset > 0 {
                        let _ = std::io::Seek::seek(&mut reader, std::io::SeekFrom::Start(start_offset));
                    }

                    loop {
                        let chunk_res = tokio::task::spawn_blocking(move || {
                            let mut buf = vec![0u8; 32 * 1024];
                            let n = std::io::Read::read(&mut reader, &mut buf)?;
                            buf.truncate(n);
                            Ok::<(ProgressiveFileReaderAlias, Vec<u8>), std::io::Error>((reader, buf))
                        })
                        .await;

                        match chunk_res {
                            Ok(Ok((r, data))) => {
                                reader = r;
                                if data.is_empty() {
                                    break;
                                }
                                if socket.write_all(&data).await.is_err() {
                                    break;
                                }
                            }
                            _ => break,
                        }
                    }
                });
            }
        });

        Ok(port)
    }
}

type ProgressiveFileReaderAlias = crate::cache::ProgressiveFileReader;
