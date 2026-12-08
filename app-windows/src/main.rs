#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod platform;

use audio::{AudioSourceSpec, PlayerEngineEvent, WindowsAudioEngine};
use navi_core::{
    Album, AlbumListType, AppLanguage, AppSettings, AudioQualityPreset, BridgeJobStatus,
    DownloadStatus, EqPreset, EqSettings, NaviCoreRuntime, OnlineTrack, RepeatMode, ServerConfig,
    ThemeVariant, Track, TrackLyrics,
};
use parking_lot::Mutex;
use platform::{credentials, resolve_appdata_dir, SmtcBridge, SystemMediaEvent};
use slint::{ComponentHandle, Image, ModelRc, SharedPixelBuffer, SharedString, Timer, TimerMode, VecModel};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, Semaphore};

slint::include_modules!();

struct PlaybackSession {
    original_queue: Vec<Track>,
    effective_queue: Vec<Track>,
    current_index: Option<usize>,
    shuffle: bool,
    repeat_mode: RepeatMode,
    scrobbled_current: bool,
    active_lyrics: Option<TrackLyrics>,
}

impl Default for PlaybackSession {
    fn default() -> Self {
        Self {
            original_queue: Vec::new(),
            effective_queue: Vec::new(),
            current_index: None,
            shuffle: false,
            repeat_mode: RepeatMode::Off,
            scrobbled_current: false,
            active_lyrics: None,
        }
    }
}

struct UiDataCache {
    quick_tracks: Vec<Track>,
    recent_albums: Vec<Album>,
    newest_albums: Vec<Album>,
    all_albums: Vec<Album>,
    collection_source_tracks: Vec<Track>,
    search_result_tracks: Vec<Track>,
    search_result_albums: Vec<Album>,
    online_search_tracks: Vec<OnlineTrack>,
    online_track_errors: HashMap<String, String>,
    online_matched_tracks: HashMap<String, Track>,
    online_search_seq: u64,
    all_playlists: Vec<navi_core::PlaylistSummary>,
    all_artists: Vec<navi_core::Artist>,
    nav_history: Vec<i32>,
    nav_forward_stack: Vec<i32>,
    offline_track_ids: HashSet<String>,
    in_flight_covers: HashSet<String>,
    decoded_covers: HashMap<String, SharedPixelBuffer<slint::Rgba8Pixel>>,
    cover_refresh_pending: bool,
}

impl Default for UiDataCache {
    fn default() -> Self {
        Self {
            quick_tracks: Vec::new(),
            recent_albums: Vec::new(),
            newest_albums: Vec::new(),
            all_albums: Vec::new(),
            collection_source_tracks: Vec::new(),
            search_result_tracks: Vec::new(),
            search_result_albums: Vec::new(),
            online_search_tracks: Vec::new(),
            online_track_errors: HashMap::new(),
            online_matched_tracks: HashMap::new(),
            online_search_seq: 0,
            all_playlists: Vec::new(),
            all_artists: Vec::new(),
            nav_history: vec![0],
            nav_forward_stack: Vec::new(),
            offline_track_ids: HashSet::new(),
            in_flight_covers: HashSet::new(),
            decoded_covers: HashMap::new(),
            cover_refresh_pending: false,
        }
    }
}

struct AppController {
    core: Arc<NaviCoreRuntime>,
    audio: Arc<WindowsAudioEngine>,
    smtc: Option<SmtcBridge>,
    session: Mutex<PlaybackSession>,
    data: Mutex<UiDataCache>,
    cover_semaphore: Arc<Semaphore>,
    ui_weak: slint::Weak<MainWindow>,
}

impl AppController {
    fn track_to_ui(self: &Arc<Self>, t: &Track) -> UiTrack {
        // Look up offline status and decoded cover inside an explicit block so `self.data.lock()`
        // is guaranteed dropped BEFORE `request_cover_decode_async` locks `self.data`!
        let (is_local, cached_cover) = {
            let d = self.data.lock();
            let local = d.offline_track_ids.contains(&t.id);
            let cov = t
                .cover_art
                .as_ref()
                .and_then(|cid| d.decoded_covers.get(cid).cloned());
            (local, cov)
        };

        let (cover_image, has_cover) = match (cached_cover, t.cover_art.as_ref()) {
            (Some(buf), _) => (Image::from_rgba8(buf), true),
            (None, Some(cov_id)) if !cov_id.is_empty() => {
                self.request_cover_decode_async(cov_id.clone(), 160);
                (Image::default(), false)
            }
            _ => (Image::default(), false),
        };

        UiTrack {
            id: t.id.clone().into(),
            title: t.title.clone().into(),
            artist: t.artist.clone().into(),
            artist_id: t.artist_id.clone().unwrap_or_default().into(),
            album: t.album.clone().into(),
            album_id: t.album_id.clone().unwrap_or_default().into(),
            duration_str: t.formatted_duration().into(),
            duration_secs: t.duration_secs as i32,
            badge: t.quality_badge().into(),
            starred: t.starred,
            is_local,
            cover_image,
            has_cover,
        }
    }

    fn album_to_ui(self: &Arc<Self>, a: &Album) -> UiAlbum {
        let cached_cover = {
            let d = self.data.lock();
            a.cover_art
                .as_ref()
                .and_then(|cid| d.decoded_covers.get(cid).cloned())
        };

        let (cover_image, has_cover) = match (cached_cover, a.cover_art.as_ref()) {
            (Some(buf), _) => (Image::from_rgba8(buf), true),
            (None, Some(cov_id)) if !cov_id.is_empty() => {
                self.request_cover_decode_async(cov_id.clone(), 256);
                (Image::default(), false)
            }
            _ => (Image::default(), false),
        };

        UiAlbum {
            id: a.id.clone().into(),
            name: a.name.clone().into(),
            artist: a.artist.clone().into(),
            year_str: a.year.map(|y| y.to_string()).unwrap_or_default().into(),
            song_count: a.song_count as i32,
            badge: "FLAC".into(),
            cover_image,
            has_cover,
        }
    }

    fn online_track_to_ui(self: &Arc<Self>, ot: &OnlineTrack, italian: bool) -> UiOnlineTrack {
        let cover_key = format!("online_cov:{}", ot.id);
        let (cached_cover, err_msg) = {
            let d = self.data.lock();
            (
                d.decoded_covers.get(&cover_key).cloned(),
                d.online_track_errors.get(&ot.id).cloned().unwrap_or_default(),
            )
        };

        let (cover_image, has_cover) = match (cached_cover, ot.cover_url.as_str()) {
            (Some(buf), _) => (Image::from_rgba8(buf), true),
            (None, url) if !url.is_empty() => {
                self.request_external_cover_decode_async(cover_key, url.to_string(), 160);
                (Image::default(), false)
            }
            _ => (Image::default(), false),
        };

        let (status_code, status_text) = if ot.already_in_library || ot.job_status == BridgeJobStatus::Completed {
            (4, "Play")
        } else {
            match ot.job_status {
                BridgeJobStatus::Idle => (0, if italian { "Aggiungi" } else { "Add" }),
                BridgeJobStatus::Queued => (1, if italian { "In coda" } else { "Queued" }),
                BridgeJobStatus::Downloading => (2, if italian { "In download..." } else { "Downloading..." }),
                BridgeJobStatus::Scanning => (3, if italian { "Scansione..." } else { "Scanning..." }),
                BridgeJobStatus::Completed => (4, "Play"),
                BridgeJobStatus::Error => (5, if italian { "Riprova" } else { "Retry" }),
            }
        };

        UiOnlineTrack {
            id: ot.id.clone().into(),
            title: ot.title.clone().into(),
            artist: ot.artist.clone().into(),
            album: ot.album.clone().into(),
            duration_str: ot.formatted_duration().into(),
            cover_image,
            has_cover,
            status_code,
            status_text: status_text.into(),
            error_text: err_msg.into(),
        }
    }

    fn request_external_cover_decode_async(
        self: &Arc<Self>,
        cover_key: String,
        image_url: String,
        size_px: u32,
    ) {
        {
            let mut guard = self.data.lock();
            if guard.decoded_covers.contains_key(&cover_key)
                || !guard.in_flight_covers.insert(cover_key.clone())
            {
                return;
            }
        }

        let ctrl = self.clone();
        let sem = self.cover_semaphore.clone();
        let rt = self.core.tokio_handle().clone();
        rt.spawn(async move {
            let _permit = sem.acquire_owned().await.ok();
            let decoded_opt = tokio::task::spawn_blocking({
                let core_c = ctrl.core.clone();
                move || {
                    let bytes = core_c.fetch_external_image_bytes(&image_url).ok()?;
                    let img = image::load_from_memory(&bytes).ok()?;
                    let thumb = img.thumbnail(size_px, size_px).to_rgba8();
                    let (w, h) = thumb.dimensions();
                    Some(SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                        thumb.as_raw(),
                        w,
                        h,
                    ))
                }
            })
            .await
            .ok()
            .flatten();

            let should_schedule_ui_refresh = {
                let mut d = ctrl.data.lock();
                d.in_flight_covers.remove(&cover_key);
                if let Some(pixel_buf) = decoded_opt {
                    if d.decoded_covers.len() >= 400 {
                        d.decoded_covers.clear();
                    }
                    d.decoded_covers.insert(cover_key, pixel_buf);
                    if !d.cover_refresh_pending {
                        d.cover_refresh_pending = true;
                        true
                    } else {
                        false
                    }
                } else {
                    false
                }
            };

            if should_schedule_ui_refresh {
                tokio::time::sleep(Duration::from_millis(200)).await;
                let ctrl_ui = ctrl.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    ctrl_ui.data.lock().cover_refresh_pending = false;
                    ctrl_ui.rebind_visible_models_with_covers();
                });
            }
        });
    }

    fn sync_online_search_ui(self: &Arc<Self>) {
        let Some(ui) = self.ui_weak.upgrade() else {
            return;
        };
        let italian = Theme::get(&ui).get_italian();
        let items = self.data.lock().online_search_tracks.clone();
        let ui_items: Vec<UiOnlineTrack> = items
            .iter()
            .map(|ot| self.online_track_to_ui(ot, italian))
            .collect();
        ui.set_online_tracks(ModelRc::new(VecModel::from(ui_items)));
    }

    fn poll_online_download_job(
        self: &Arc<Self>,
        online_track_id: String,
        job_id: String,
        fallback_title: String,
        fallback_artist: String,
    ) {
        let ctrl = self.clone();
        self.core.tokio_handle().spawn(async move {
            for _ in 0..160 {
                tokio::time::sleep(Duration::from_millis(1200)).await;
                let core_c = ctrl.core.clone();
                let jid = job_id.clone();
                let status_res =
                    tokio::task::spawn_blocking(move || core_c.get_online_download_status(jid))
                        .await;

                let Ok(Ok(job)) = status_res else {
                    if let Ok(Err(err)) = status_res {
                        let c_err = ctrl.clone();
                        let tid_err = online_track_id.clone();
                        let msg = err.user_message(true);
                        let _ = slint::invoke_from_event_loop(move || {
                            {
                                let mut d = c_err.data.lock();
                                if let Some(it) = d.online_search_tracks.iter_mut().find(|x| x.id == tid_err) {
                                    it.job_status = BridgeJobStatus::Error;
                                }
                                d.online_track_errors.insert(tid_err, msg);
                            }
                            c_err.sync_online_search_ui();
                        });
                    }
                    break;
                };

                let terminal = matches!(job.status, BridgeJobStatus::Completed | BridgeJobStatus::Error);
                let mut resolved_track: Option<Track> = None;
                let mut refreshed_local: Option<(Vec<Track>, Vec<Album>)> = None;

                if job.status == BridgeJobStatus::Completed {
                    let core_r = ctrl.core.clone();
                    let matched_id = job.matched_track_id.clone();
                    let ft = fallback_title.clone();
                    let fa = fallback_artist.clone();
                    resolved_track = tokio::task::spawn_blocking(move || {
                        if let Some(id) = matched_id {
                            if let Ok(t) = core_r.get_song_by_id(id) {
                                return Some(t);
                            }
                        }
                        let q = if fa.is_empty() { ft.clone() } else { format!("{ft} {fa}") };
                        core_r.search(q).ok().and_then(|sr| sr.songs.into_iter().next())
                    })
                    .await
                    .ok()
                    .flatten();

                    // Also refresh local Navidrome search results if query is still active
                    let current_query = ctrl.ui_weak.upgrade().map(|u| u.get_search_query().to_string());
                    if let Some(q) = current_query {
                        if !q.trim().is_empty() {
                            let core_s = ctrl.core.clone();
                            refreshed_local = tokio::task::spawn_blocking(move || {
                                core_s.search(q).ok().map(|sr| (sr.songs, sr.albums))
                            })
                            .await
                            .ok()
                            .flatten();
                        }
                    }
                }

                let c_ui = ctrl.clone();
                let tid_ui = online_track_id.clone();
                let j_status = job.status;
                let j_matched = job.matched_track_id.clone();
                let j_error = job.error.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    {
                        let mut d = c_ui.data.lock();
                        if let Some(it) = d.online_search_tracks.iter_mut().find(|x| x.id == tid_ui) {
                            it.job_status = j_status;
                            if let Some(mid) = j_matched {
                                it.matched_track_id = Some(mid);
                            }
                            if j_status == BridgeJobStatus::Completed {
                                it.already_in_library = true;
                            }
                        }
                        if let Some(tr) = resolved_track {
                            if let Some(it) = d.online_search_tracks.iter_mut().find(|x| x.id == tid_ui) {
                                it.matched_track_id = Some(tr.id.clone());
                            }
                            d.online_matched_tracks.insert(tid_ui.clone(), tr);
                        }
                        if j_status == BridgeJobStatus::Error {
                            d.online_track_errors.insert(
                                tid_ui,
                                j_error.unwrap_or_else(|| "Errore durante il download".into()),
                            );
                        } else {
                            d.online_track_errors.remove(&tid_ui);
                        }
                        if let Some((songs, albums)) = refreshed_local {
                            d.search_result_tracks = songs;
                            d.search_result_albums = albums;
                        }
                    }
                    c_ui.sync_online_search_ui();
                    if let Some(ui) = c_ui.ui_weak.upgrade() {
                        if ui.get_active_page() == 1 {
                            let (albs, trs) = {
                                let d = c_ui.data.lock();
                                (d.search_result_albums.clone(), d.search_result_tracks.clone())
                            };
                            let alb_ui: Vec<UiAlbum> = albs.iter().map(|a| c_ui.album_to_ui(a)).collect();
                            let tr_ui: Vec<UiTrack> = trs.iter().map(|t| c_ui.track_to_ui(t)).collect();
                            ui.set_search_albums(ModelRc::new(VecModel::from(alb_ui)));
                            ui.set_search_tracks(ModelRc::new(VecModel::from(tr_ui)));
                        }
                    }
                });

                if terminal {
                    break;
                }
            }
        });
    }

    /// Fetches, downscales, and decodes cover art off the UI thread with bounded concurrency (max 4),
    /// storing decoded thumbnails in RAM and batching UI model updates every 200ms.
    fn request_cover_decode_async(self: &Arc<Self>, cover_id: String, size_px: u32) {
        {
            let mut guard = self.data.lock();
            if guard.decoded_covers.contains_key(&cover_id)
                || !guard.in_flight_covers.insert(cover_id.clone())
            {
                return;
            }
        }

        let ctrl = self.clone();
        let sem = self.cover_semaphore.clone();
        let rt = self.core.tokio_handle().clone();
        rt.spawn(async move {
            let _permit = sem.acquire_owned().await.ok();

            let path_opt = tokio::task::spawn_blocking({
                let core_c = ctrl.core.clone();
                let cid = cover_id.clone();
                move || core_c.get_cover_cached_file(cid, size_px).ok().flatten()
            })
            .await
            .ok()
            .flatten();

            let decoded_opt = if let Some(path_str) = path_opt {
                tokio::task::spawn_blocking(move || {
                    let bytes = std::fs::read(&path_str).ok()?;
                    let img = image::load_from_memory(&bytes).ok()?;
                    let thumb = img.thumbnail(size_px, size_px).to_rgba8();
                    let (w, h) = thumb.dimensions();
                    Some(SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                        thumb.as_raw(),
                        w,
                        h,
                    ))
                })
                .await
                .ok()
                .flatten()
            } else {
                None
            };

            let should_schedule_ui_refresh = {
                let mut d = ctrl.data.lock();
                d.in_flight_covers.remove(&cover_id);
                if let Some(pixel_buf) = decoded_opt {
                    // Cap decoded in-memory thumbnails at 400 to keep RAM minimal
                    if d.decoded_covers.len() >= 400 {
                        d.decoded_covers.clear();
                    }
                    d.decoded_covers.insert(cover_id, pixel_buf);
                    if !d.cover_refresh_pending {
                        d.cover_refresh_pending = true;
                        true
                    } else {
                        false
                    }
                } else {
                    false
                }
            };

            if should_schedule_ui_refresh {
                tokio::time::sleep(Duration::from_millis(200)).await;
                let ctrl_ui = ctrl.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    ctrl_ui.data.lock().cover_refresh_pending = false;
                    ctrl_ui.rebind_visible_models_with_covers();
                });
            }
        });
    }

    fn rebind_visible_models_with_covers(self: &Arc<Self>) {
        let Some(ui) = self.ui_weak.upgrade() else {
            return;
        };
        let (quick, recent_alb, newest_alb, all_alb, coll_tracks, search_alb, search_tr) = {
            let d = self.data.lock();
            (
                d.quick_tracks.clone(),
                d.recent_albums.clone(),
                d.newest_albums.clone(),
                d.all_albums.clone(),
                d.collection_source_tracks.clone(),
                d.search_result_albums.clone(),
                d.search_result_tracks.clone(),
            )
        };

        let active_page = ui.get_active_page();
        if active_page == 0 {
            let quick_ui: Vec<UiTrack> = quick.iter().map(|t| self.track_to_ui(t)).collect();
            let recent_ui: Vec<UiAlbum> = recent_alb.iter().map(|a| self.album_to_ui(a)).collect();
            let newest_ui: Vec<UiAlbum> = newest_alb.iter().map(|a| self.album_to_ui(a)).collect();
            ui.set_quick_tracks(ModelRc::new(VecModel::from(quick_ui)));
            ui.set_recent_albums(ModelRc::new(VecModel::from(recent_ui)));
            ui.set_newest_albums(ModelRc::new(VecModel::from(newest_ui)));
        } else if active_page == 1 {
            let alb_ui: Vec<UiAlbum> = search_alb.iter().map(|a| self.album_to_ui(a)).collect();
            let tr_ui: Vec<UiTrack> = search_tr.iter().map(|t| self.track_to_ui(t)).collect();
            ui.set_search_albums(ModelRc::new(VecModel::from(alb_ui)));
            ui.set_search_tracks(ModelRc::new(VecModel::from(tr_ui)));
            self.sync_online_search_ui();
        } else if active_page == 2 {
            let fl = ui.get_collection_filter().to_lowercase();
            let filtered: Vec<UiTrack> = coll_tracks
                .iter()
                .filter(|t| {
                    fl.is_empty()
                        || t.title.to_lowercase().contains(&fl)
                        || t.artist.to_lowercase().contains(&fl)
                        || t.album.to_lowercase().contains(&fl)
                })
                .map(|t| self.track_to_ui(t))
                .collect();
            ui.set_collection_tracks(ModelRc::new(VecModel::from(filtered)));
        } else if active_page == 5 {
            let all_alb_ui: Vec<UiAlbum> = all_alb.iter().map(|a| self.album_to_ui(a)).collect();
            ui.set_all_albums(ModelRc::new(VecModel::from(all_alb_ui)));
        }
        self.sync_player_bar_and_queue_ui();
    }

    fn apply_saved_settings_to_ui(&self, ui: &MainWindow) {
        if let Ok(settings) = self.core.get_app_settings() {
            Theme::get(ui).set_oled_mode(settings.theme == ThemeVariant::OledPureDark);
            Theme::get(ui).set_italian(settings.language == AppLanguage::Italian);

            ui.set_stream_quality_idx(match settings.stream_quality {
                AudioQualityPreset::LosslessOriginal => 0,
                AudioQualityPreset::High320 => 1,
                AudioQualityPreset::Auto192 => 2,
            });
            ui.set_cache_limit_mb(settings.cache_limit_mb as i32);
            ui.set_crossfade_secs(settings.crossfade_secs as i32);
            ui.set_prefetch_enabled(settings.prefetch_enabled);
            ui.set_wifi_only(settings.wifi_only);
            ui.set_original_flac(settings.download_original_file);
            ui.set_downloads_dir(settings.download_dir.into());
            self.audio.set_crossfade_secs(settings.crossfade_secs);
        }

        if let Ok(eq) = self.core.get_eq_settings() {
            ui.set_eq_enabled(eq.enabled);
            ui.set_eq_preamp(eq.preamp_db);
            ui.set_active_preset_id(eq.active_preset_id.into());
            let bands_vec: Vec<f32> = (0..10)
                .map(|i| eq.gains_db.get(i).copied().unwrap_or(0.0))
                .collect();
            ui.set_eq_bands(ModelRc::new(VecModel::from(bands_vec)));
        }
        self.refresh_eq_presets_ui(ui);
        self.refresh_downloads_and_storage_ui(ui);
    }

    fn refresh_eq_presets_ui(&self, ui: &MainWindow) {
        if let Ok(presets) = self.core.get_eq_presets() {
            let models: Vec<UiEqPreset> = presets
                .into_iter()
                .map(|p| UiEqPreset {
                    id: p.id.into(),
                    name: p.name.into(),
                    is_builtin: p.is_builtin,
                })
                .collect();
            ui.set_eq_presets(ModelRc::new(VecModel::from(models)));
        }
    }

    fn refresh_downloads_and_storage_ui(&self, ui: &MainWindow) {
        if let Ok(stats) = self.core.get_storage_stats() {
            let dl_mb = (stats.offline_downloads_bytes as f64) / (1024.0 * 1024.0);
            let cache_mb = (stats.cache_used_bytes as f64) / (1024.0 * 1024.0);
            let limit_mb = (stats.cache_limit_bytes as f64) / (1024.0 * 1024.0);
            let ratio = if stats.cache_limit_bytes > 0 {
                ((stats.cache_used_bytes as f64) / (stats.cache_limit_bytes as f64))
                    .clamp(0.0, 1.0) as f32
            } else {
                0.0
            };
            ui.set_cache_usage_ratio(ratio);
            ui.set_storage_summary(
                format!(
                    "Offline: {:.1} MB ({} brani) • Cache LRU: {:.1} MB / {:.0} MB ({} brani)",
                    dl_mb,
                    stats.offline_tracks_count,
                    cache_mb,
                    limit_mb,
                    stats.cached_tracks_count
                )
                .into(),
            );
        }

        if let Ok(items) = self.core.list_downloads() {
            let ui_items: Vec<UiDownload> = items
                .into_iter()
                .map(|d| {
                    let (code, txt) = match d.status {
                        DownloadStatus::Queued => (0, "IN CODA"),
                        DownloadStatus::Downloading => (1, "DOWNLOAD"),
                        DownloadStatus::Paused => (2, "IN PAUSA"),
                        DownloadStatus::Completed => (3, "SCARICATO"),
                        DownloadStatus::Failed => (4, "ERRORE"),
                        DownloadStatus::Cancelled => (4, "ANNULLATO"),
                    };
                    let ratio = if d.status == DownloadStatus::Completed {
                        1.0
                    } else if d.total_bytes > 0 {
                        ((d.bytes_downloaded as f64) / (d.total_bytes as f64)).clamp(0.0, 1.0)
                            as f32
                    } else {
                        0.0
                    };
                    let size_text = format!(
                        "{:.1} MB",
                        (d.bytes_downloaded.max(d.total_bytes) as f64) / (1024.0 * 1024.0)
                    );
                    UiDownload {
                        track_id: d.track_id.into(),
                        title: d.track.title.into(),
                        artist: d.track.artist.into(),
                        group_name: d.group_name.unwrap_or_default().into(),
                        status_text: txt.into(),
                        status_code: code,
                        progress_ratio: ratio,
                        size_text: size_text.into(),
                    }
                })
                .collect();
            ui.set_downloads(ModelRc::new(VecModel::from(ui_items)));
        }
    }

    fn refresh_wishlist_ui(&self, ui: &MainWindow) {
        if let Ok(list) = self.core.list_wishlist() {
            let models: Vec<UiWishlist> = list
                .into_iter()
                .map(|w| UiWishlist {
                    id: w.id as i32,
                    title: w.title.into(),
                    artist: w.artist.into(),
                    kind: w.item_kind.into(),
                    available: w.status == navi_core::WishlistStatus::AvailableOnServer,
                    matched_track_id: w.matched_track_id.unwrap_or_default().into(),
                    matched_album_id: w.matched_album_id.unwrap_or_default().into(),
                    badge: w.matched_quality.unwrap_or_default().into(),
                })
                .collect();
            ui.set_wishlist_items(ModelRc::new(VecModel::from(models)));
        }
    }

    fn refresh_dashboard_and_library(self: &Arc<Self>) {
        let ctrl = self.clone();
        self.core.tokio_handle().spawn(async move {
            let core = ctrl.core.clone();
            let result = tokio::task::spawn_blocking(move || {
                let quick = core.get_random_songs(6, None).unwrap_or_default();
                let recent_alb = core
                    .get_album_list(AlbumListType::Recent, 10, 0, None)
                    .unwrap_or_default();
                let newest_alb = core
                    .get_album_list(AlbumListType::Newest, 12, 0, None)
                    .unwrap_or_default();
                let all_alb = core
                    .get_album_list(AlbumListType::AlphabeticalByName, 60, 0, None)
                    .unwrap_or_default();
                let playlists = core.get_playlists().unwrap_or_default();
                let artists = core.get_artists().unwrap_or_default();
                let genres = core.get_genres().unwrap_or_default();
                let starred = core.get_starred().ok();
                let recent_searches = core.get_recent_searches().unwrap_or_default();
                let offline_ids: HashSet<String> = core
                    .list_offline_tracks()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|t| t.id)
                    .collect();
                (
                    quick,
                    recent_alb,
                    newest_alb,
                    all_alb,
                    playlists,
                    artists,
                    genres,
                    starred,
                    recent_searches,
                    offline_ids,
                )
            })
            .await;

            let Ok((
                quick,
                recent_alb,
                newest_alb,
                all_alb,
                playlists,
                artists,
                genres,
                starred,
                recent_searches,
                offline_ids,
            )) = result
            else {
                return;
            };

            let ctrl_ui = ctrl.clone();
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = ctrl_ui.ui_weak.upgrade() else {
                    return;
                };
                {
                    let mut d = ctrl_ui.data.lock();
                    d.quick_tracks = quick.clone();
                    d.recent_albums = recent_alb.clone();
                    d.newest_albums = newest_alb.clone();
                    d.all_albums = all_alb.clone();
                    d.all_playlists = playlists.clone();
                    d.all_artists = artists.clone();
                    d.offline_track_ids = offline_ids;
                }

                let quick_ui: Vec<UiTrack> = quick.iter().map(|t| ctrl_ui.track_to_ui(t)).collect();
                let recent_ui: Vec<UiAlbum> =
                    recent_alb.iter().map(|a| ctrl_ui.album_to_ui(a)).collect();
                let newest_ui: Vec<UiAlbum> =
                    newest_alb.iter().map(|a| ctrl_ui.album_to_ui(a)).collect();
                let all_alb_ui: Vec<UiAlbum> =
                    all_alb.iter().map(|a| ctrl_ui.album_to_ui(a)).collect();

                let pl_ui: Vec<UiPlaylist> = playlists
                    .iter()
                    .map(|p| UiPlaylist {
                        id: p.id.clone().into(),
                        name: p.name.clone().into(),
                        song_count: p.song_count as i32,
                        duration_str: format!("{} min", p.duration_secs / 60).into(),
                    })
                    .collect();

                let ar_ui: Vec<UiArtist> = artists
                    .iter()
                    .map(|a| UiArtist {
                        id: a.id.clone().into(),
                        name: a.name.clone().into(),
                        album_count: a.album_count as i32,
                        initial: a
                            .name
                            .chars()
                            .next()
                            .unwrap_or('A')
                            .to_uppercase()
                            .to_string()
                            .into(),
                    })
                    .collect();

                let genre_ui: Vec<UiGenre> = genres
                    .into_iter()
                    .enumerate()
                    .take(12)
                    .map(|(idx, g)| UiGenre {
                        name: g.name.into(),
                        song_count: g.song_count as i32,
                        album_count: g.album_count as i32,
                        color_index: idx as i32,
                    })
                    .collect();

                let rec_q: Vec<SharedString> =
                    recent_searches.into_iter().map(SharedString::from).collect();

                ui.set_quick_tracks(ModelRc::new(VecModel::from(quick_ui)));
                ui.set_recent_albums(ModelRc::new(VecModel::from(recent_ui)));
                ui.set_newest_albums(ModelRc::new(VecModel::from(newest_ui)));
                ui.set_all_albums(ModelRc::new(VecModel::from(all_alb_ui)));
                ui.set_playlists(ModelRc::new(VecModel::from(pl_ui)));
                ui.set_artists(ModelRc::new(VecModel::from(ar_ui)));
                ui.set_genres(ModelRc::new(VecModel::from(genre_ui)));
                ui.set_recent_searches(ModelRc::new(VecModel::from(rec_q)));

                if let Some(st) = starred {
                    ui.set_favorites_count(st.songs.len() as i32);
                }
                ctrl_ui.refresh_wishlist_ui(&ui);
                ctrl_ui.refresh_downloads_and_storage_ui(&ui);
            });
        });
    }

    // --- Queue, Gapless Preload & 3-Track Sliding-Window Prefetch ---

    fn start_queue_playback(self: &Arc<Self>, tracks: Vec<Track>, start_idx: usize, shuffle: bool) {
        if tracks.is_empty() {
            return;
        }
        let chosen = tracks.get(start_idx).cloned().unwrap_or_else(|| tracks[0].clone());
        let mut effective = tracks.clone();
        let mut active_idx = start_idx.min(tracks.len() - 1);

        if shuffle && effective.len() > 1 {
            effective.retain(|t| t.id != chosen.id);
            // Fisher-Yates deterministic-quality shuffle using system entropy
            use std::collections::hash_map::RandomState;
            use std::hash::{BuildHasher, Hasher};
            let s = RandomState::new();
            for i in (1..effective.len()).rev() {
                let mut h = s.build_hasher();
                h.write_usize(i);
                let j = (h.finish() as usize) % (i + 1);
                effective.swap(i, j);
            }
            effective.insert(0, chosen);
            active_idx = 0;
        }

        {
            let mut sess = self.session.lock();
            sess.original_queue = tracks;
            sess.effective_queue = effective;
            sess.current_index = Some(active_idx);
            sess.shuffle = shuffle;
            sess.scrobbled_current = false;
            sess.active_lyrics = None;
        }

        if let Some(ui) = self.ui_weak.upgrade() {
            ui.set_shuffle_on(shuffle);
        }
        self.load_and_play_current_index(false);
    }

    fn load_and_play_current_index(self: &Arc<Self>, already_transitioned_gapless: bool) {
        let (track_opt, next_track_opt, queue_snapshot, cur_idx, repeat_mode) = {
            let mut sess = self.session.lock();
            sess.scrobbled_current = false;
            sess.active_lyrics = None;
            let cur_idx = sess.current_index;
            let cur_t = cur_idx.and_then(|i| sess.effective_queue.get(i).cloned());
            let next_t = self.peek_next_track_locked(&sess);
            (
                cur_t,
                next_t,
                sess.effective_queue.clone(),
                cur_idx,
                sess.repeat_mode,
            )
        };

        // Update 3-track sliding-window disk prefetcher immediately!
        self.core.notify_queue_state(
            queue_snapshot.clone(),
            cur_idx.map(|i| i as u32),
            repeat_mode,
        );

        let Some(track) = track_opt else {
            self.audio.stop();
            if let Some(ref smtc) = self.smtc {
                smtc.update_playback_state(false, false);
            }
            return;
        };

        if !already_transitioned_gapless {
            match self.open_audio_source_for_track(&track) {
                Ok(src) => self.audio.load_and_play(src),
                Err(err) => {
                    log::warn!("Playback unavailable for {}: {err}", track.title);
                    return;
                }
            }
        }

        // Preload immediate next track into gapless secondary decoder if already local/cached
        if let Some(ref nt) = next_track_opt {
            if let Ok(Some(local_path)) = self.core.cache_manager().resolve_local_audio(&nt.id) {
                self.audio.preload_next_gapless(Some(AudioSourceSpec::LocalFile {
                    path: local_path,
                    hint_ext: nt.suffix.clone(),
                }));
            } else {
                self.audio.preload_next_gapless(None);
            }
        } else {
            self.audio.preload_next_gapless(None);
        }

        // Update SMTC & Windows UI
        if let Some(ref smtc) = self.smtc {
            smtc.update_metadata(&track.title, &track.artist, &track.album);
            smtc.update_playback_state(true, true);
        }

        let _ = self.core.record_play(track.clone());
        let core_scrobble = self.core.clone();
        let tid = track.id.clone();
        self.core.tokio_handle().spawn(async move {
            let _ = tokio::task::spawn_blocking(move || core_scrobble.scrobble(tid, false)).await;
        });

        // Fetch lyrics asynchronously
        let ctrl_lyr = self.clone();
        let track_lyr = track.clone();
        self.core.tokio_handle().spawn(async move {
            let core_l = ctrl_lyr.core.clone();
            let tl = track_lyr.clone();
            let lyr = tokio::task::spawn_blocking(move || core_l.get_lyrics(tl).ok().flatten())
                .await
                .ok()
                .flatten();
            let _ = slint::invoke_from_event_loop(move || {
                ctrl_lyr.session.lock().active_lyrics = lyr.clone();
                if let Some(ui) = ctrl_lyr.ui_weak.upgrade() {
                    let lines: Vec<UiLyricLine> = lyr
                        .map(|l| {
                            l.lines
                                .into_iter()
                                .map(|ln| UiLyricLine {
                                    text: ln.text.into(),
                                    active: false,
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    ui.set_lyric_lines(ModelRc::new(VecModel::from(lines)));
                }
            });
        });

        self.sync_player_bar_and_queue_ui();
    }

    fn open_audio_source_for_track(&self, track: &Track) -> Result<AudioSourceSpec, String> {
        if let Ok(Some(local_path)) = self.core.cache_manager().resolve_local_audio(&track.id) {
            return Ok(AudioSourceSpec::LocalFile {
                path: local_path,
                hint_ext: track.suffix.clone(),
            });
        }
        // Stream progressively while caching to disk so mid-song network drops never interrupt playback!
        let handle = self
            .core
            .transfer_engine()
            .open_progressive_stream(track)
            .map_err(|e| e.user_message(true))?;
        let reader = handle.open_reader().map_err(|e| e.to_string())?;
        Ok(AudioSourceSpec::Progressive {
            reader,
            hint_ext: track.suffix.clone(),
        })
    }

    fn peek_next_track_locked(&self, sess: &PlaybackSession) -> Option<Track> {
        let idx = sess.current_index?;
        if sess.effective_queue.is_empty() {
            return None;
        }
        match sess.repeat_mode {
            RepeatMode::One => sess.effective_queue.get(idx).cloned(),
            RepeatMode::All => {
                let next_idx = (idx + 1) % sess.effective_queue.len();
                sess.effective_queue.get(next_idx).cloned()
            }
            RepeatMode::Off => sess.effective_queue.get(idx + 1).cloned(),
        }
    }

    fn advance_track(self: &Arc<Self>, manual_skip: bool, already_gapless: bool) {
        let should_play = {
            let mut sess = self.session.lock();
            let Some(idx) = sess.current_index else {
                return;
            };
            let len = sess.effective_queue.len();
            if len == 0 {
                return;
            }
            match sess.repeat_mode {
                RepeatMode::One if !manual_skip => {
                    sess.current_index = Some(idx);
                    true
                }
                RepeatMode::All => {
                    sess.current_index = Some((idx + 1) % len);
                    true
                }
                _ => {
                    if idx + 1 < len {
                        sess.current_index = Some(idx + 1);
                        true
                    } else {
                        false
                    }
                }
            }
        };

        if should_play {
            self.load_and_play_current_index(already_gapless);
        } else {
            self.audio.stop();
            self.sync_player_bar_and_queue_ui();
        }
    }

    fn previous_track(self: &Arc<Self>) {
        if self.audio.position_ms() > 3_500 {
            self.audio.seek_seconds(0.0);
            return;
        }
        let changed = {
            let mut sess = self.session.lock();
            if let Some(idx) = sess.current_index {
                if idx > 0 {
                    sess.current_index = Some(idx - 1);
                    true
                } else if sess.repeat_mode == RepeatMode::All && !sess.effective_queue.is_empty() {
                    sess.current_index = Some(sess.effective_queue.len() - 1);
                    true
                } else {
                    false
                }
            } else {
                false
            }
        };
        if changed {
            self.load_and_play_current_index(false);
        } else {
            self.audio.seek_seconds(0.0);
        }
    }

    fn sync_player_bar_and_queue_ui(self: &Arc<Self>) {
        let Some(ui) = self.ui_weak.upgrade() else {
            return;
        };
        let (cur_idx, cur_track, queue_snapshot) = {
            let sess = self.session.lock();
            let ct = sess
                .current_index
                .and_then(|i| sess.effective_queue.get(i).cloned());
            (sess.current_index, ct, sess.effective_queue.clone())
        };

        if let Some(idx) = cur_idx {
            if let Some(ref cur) = cur_track {
                ui.set_current_track(self.track_to_ui(cur));
                ui.set_current_track_id(cur.id.clone().into());
                ui.set_has_track(true);
                ui.set_duration_text(cur.formatted_duration().into());
            }
            ui.set_current_queue_index(idx as i32);
        } else {
            ui.set_has_track(false);
            ui.set_current_track_id("".into());
            ui.set_current_queue_index(-1);
        }

        let q_models: Vec<UiTrack> = queue_snapshot
            .iter()
            .map(|t| self.track_to_ui(t))
            .collect();
        ui.set_queue_tracks(ModelRc::new(VecModel::from(q_models)));
        ui.set_is_playing(self.audio.is_playing());
    }

    fn load_collection_into_ui(
        self: &Arc<Self>,
        ui: &MainWindow,
        badge: &str,
        title: &str,
        subtitle: &str,
        icon: &str,
        tracks: Vec<Track>,
    ) {
        self.data.lock().collection_source_tracks = tracks.clone();
        let ui_tracks: Vec<UiTrack> = tracks.iter().map(|t| self.track_to_ui(t)).collect();
        ui.set_collection_badge(badge.into());
        ui.set_collection_title(title.into());
        ui.set_collection_subtitle(subtitle.into());
        ui.set_collection_icon(icon.into());
        ui.set_collection_has_cover(false);
        ui.set_collection_filter("".into());
        ui.set_collection_tracks(ModelRc::new(VecModel::from(ui_tracks)));
        ui.set_top_section_title(title.into());
        ui.set_active_page(2);
    }
}

fn format_mm_ss(total_secs: u64) -> String {
    format!("{}:{:02}", total_secs / 60, total_secs % 60)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let _ = env_logger::try_init();

    let appdata = resolve_appdata_dir();
    let core = NaviCoreRuntime::new(appdata.to_string_lossy().to_string())?;

    let (engine_ev_tx, mut engine_ev_rx) = mpsc::unbounded_channel::<PlayerEngineEvent>();
    let audio = Arc::new(WindowsAudioEngine::new(core.eq_handle(), engine_ev_tx));

    let (smtc_tx, mut smtc_rx) = mpsc::unbounded_channel::<SystemMediaEvent>();
    #[cfg(windows)]
    let smtc = SmtcBridge::new(smtc_tx);
    #[cfg(not(windows))]
    let smtc = {
        let _ = smtc_tx;
        None
    };

    let ui = MainWindow::new()?;
    let ctrl = Arc::new(AppController {
        core: core.clone(),
        audio: audio.clone(),
        smtc,
        session: Mutex::new(PlaybackSession::default()),
        data: Mutex::new(UiDataCache::default()),
        cover_semaphore: Arc::new(Semaphore::new(4)),
        ui_weak: ui.as_weak(),
    });

    ctrl.apply_saved_settings_to_ui(&ui);

    // Auto-restore session from SQLite config + Windows Credential Manager (`WinCred`)
    if let Ok(Some(saved_cfg)) = core.get_saved_server_config() {
        ui.set_server_url(saved_cfg.base_url.clone().into());
        ui.set_username(saved_cfg.username.clone().into());
        ui.set_accept_invalid_certs(saved_cfg.accept_invalid_certs);

        if let Some(saved_pass) = credentials::load_password() {
            if !saved_pass.is_empty() && core.restore_session(saved_pass).unwrap_or(false) {
                ui.set_logged_in(true);
                ctrl.refresh_dashboard_and_library();
            }
        }
    }

    // Wire Audio Engine & SMTC reactive channels onto Slint event loop (zero busy-polling!)
    {
        let ctrl_ev = ctrl.clone();
        core.tokio_handle().spawn(async move {
            while let Some(ev) = engine_ev_rx.recv().await {
                let c = ctrl_ev.clone();
                let _ = slint::invoke_from_event_loop(move || match ev {
                    PlayerEngineEvent::TrackFinished {
                        transitioned_to_preloaded,
                    } => {
                        c.advance_track(false, transitioned_to_preloaded);
                    }
                    PlayerEngineEvent::DecodeError(msg) => {
                        log::warn!("Audio decode warning: {msg}");
                    }
                });
            }
        });
    }

    {
        let ctrl_smtc = ctrl.clone();
        core.tokio_handle().spawn(async move {
            while let Some(ev) = smtc_rx.recv().await {
                let c = ctrl_smtc.clone();
                let _ = slint::invoke_from_event_loop(move || match ev {
                    SystemMediaEvent::Play => {
                        c.audio.set_playing(true);
                        c.sync_player_bar_and_queue_ui();
                    }
                    SystemMediaEvent::Pause => {
                        c.audio.set_playing(false);
                        c.sync_player_bar_and_queue_ui();
                    }
                    SystemMediaEvent::Next => c.advance_track(true, false),
                    SystemMediaEvent::Previous => c.previous_track(),
                    SystemMediaEvent::Stop => {
                        c.audio.stop();
                        c.sync_player_bar_and_queue_ui();
                    }
                });
            }
        });
    }

    // Lightweight UI timeline refresh timer (ticks at 500ms ONLY to update progress label when playing!)
    let timeline_timer = Timer::default();
    {
        let ctrl_t = ctrl.clone();
        timeline_timer.start(TimerMode::Repeated, Duration::from_millis(500), move || {
            let Some(ui) = ctrl_t.ui_weak.upgrade() else {
                return;
            };
            let is_playing = ctrl_t.audio.is_playing();
            if ui.get_is_playing() != is_playing {
                ui.set_is_playing(is_playing);
                if let Some(ref smtc) = ctrl_t.smtc {
                    smtc.update_playback_state(is_playing, ui.get_has_track());
                }
            }
            if is_playing {
                let pos_ms = ctrl_t.audio.position_ms();
                let mut dur_ms = ctrl_t.audio.duration_ms();
                let mut should_scrobble: Option<String> = None;

                {
                    let mut sess = ctrl_t.session.lock();
                    if let Some(idx) = sess.current_index {
                        if let Some(cur) = sess.effective_queue.get(idx).cloned() {
                            if dur_ms == 0 {
                                dur_ms = (cur.duration_secs as u64) * 1000;
                            }
                            // Subsonic scrobble submission rule: >= 50% played or >= 240s
                            if !sess.scrobbled_current
                                && dur_ms >= 30_000
                                && (pos_ms >= dur_ms / 2 || pos_ms >= 240_000)
                            {
                                sess.scrobbled_current = true;
                                should_scrobble = Some(cur.id.clone());
                            }
                            // Preload gapless next track as soon as prefetch finishes caching it!
                            if pos_ms + 8_000 >= dur_ms {
                                if let Some(nt) = ctrl_t.peek_next_track_locked(&sess) {
                                    if let Ok(Some(lp)) =
                                        ctrl_t.core.cache_manager().resolve_local_audio(&nt.id)
                                    {
                                        ctrl_t.audio.preload_next_gapless(Some(
                                            AudioSourceSpec::LocalFile {
                                                path: lp,
                                                hint_ext: nt.suffix.clone(),
                                            },
                                        ));
                                    }
                                }
                            }
                        }
                    }

                    // Highlight active synced lyric line
                    if let Some(ref lyr) = sess.active_lyrics {
                        if lyr.synced && !lyr.lines.is_empty() {
                            let p = pos_ms as i64;
                            let active_i = lyr
                                .lines
                                .iter()
                                .rposition(|l| l.start_ms.unwrap_or(i64::MAX) <= p);
                            let updated: Vec<UiLyricLine> = lyr
                                .lines
                                .iter()
                                .enumerate()
                                .map(|(i, l)| UiLyricLine {
                                    text: l.text.clone().into(),
                                    active: Some(i) == active_i,
                                })
                                .collect();
                            ui.set_lyric_lines(ModelRc::new(VecModel::from(updated)));
                        }
                    }
                }

                ui.set_elapsed_text(format_mm_ss(pos_ms / 1000).into());
                if dur_ms > 0 {
                    ui.set_playback_progress(
                        ((pos_ms as f64) / (dur_ms as f64)).clamp(0.0, 1.0) as f32,
                    );
                }

                if let Some(tid) = should_scrobble {
                    let core_s = ctrl_t.core.clone();
                    ctrl_t.core.tokio_handle().spawn(async move {
                        let _ = tokio::task::spawn_blocking(move || core_s.scrobble(tid, true)).await;
                    });
                }
            }

            // Refresh download progress bar only while on the Downloads page (page 4)
            if ui.get_active_page() == 4 {
                ctrl_t.refresh_downloads_and_storage_ui(&ui);
            }
        });
    }

    // --- Login & Connection Callbacks ---
    {
        let c = ctrl.clone();
        ui.on_test_connection(move || {
            let Some(ui) = c.ui_weak.upgrade() else { return };
            let cfg = ServerConfig {
                base_url: ui.get_server_url().to_string(),
                username: ui.get_username().to_string(),
                accept_invalid_certs: ui.get_accept_invalid_certs(),
            };
            let mut pass = ui.get_password().to_string();
            if pass.is_empty() {
                pass = credentials::load_password().unwrap_or_default();
            }
            let italian = Theme::get(&ui).get_italian();
            ui.set_login_busy(true);
            ui.set_login_error(false);
            ui.set_login_status(if italian { "Verifica ping..." } else { "Testing ping..." }.into());

            let c_bg = c.clone();
            c.core.tokio_handle().spawn(async move {
                let core_c = c_bg.core.clone();
                let res = tokio::task::spawn_blocking(move || core_c.test_connection(cfg, pass)).await;
                let _ = slint::invoke_from_event_loop(move || {
                    let Some(ui) = c_bg.ui_weak.upgrade() else { return };
                    ui.set_login_busy(false);
                    match res {
                        Ok(Ok(info)) => {
                            ui.set_login_error(false);
                            ui.set_login_status(
                                format!(
                                    "Online • {} • {} ms",
                                    info.server_version.unwrap_or(info.api_version),
                                    info.latency_ms
                                )
                                .into(),
                            );
                        }
                        Ok(Err(e)) => {
                            ui.set_login_error(true);
                            ui.set_login_status(e.user_message(italian).into());
                        }
                        Err(_) => {
                            ui.set_login_error(true);
                        }
                    }
                });
            });
        });
    }

    {
        let c = ctrl.clone();
        ui.on_save_and_connect(move || {
            let Some(ui) = c.ui_weak.upgrade() else { return };
            let cfg = ServerConfig {
                base_url: ui.get_server_url().to_string(),
                username: ui.get_username().to_string(),
                accept_invalid_certs: ui.get_accept_invalid_certs(),
            };
            let mut pass = ui.get_password().to_string();
            if pass.is_empty() {
                pass = credentials::load_password().unwrap_or_default();
            }
            let italian = Theme::get(&ui).get_italian();
            ui.set_login_busy(true);

            let c_bg = c.clone();
            c.core.tokio_handle().spawn(async move {
                let core_c = c_bg.core.clone();
                let cfg_c = cfg.clone();
                let pass_c = pass.clone();
                let res =
                    tokio::task::spawn_blocking(move || core_c.connect_and_save(cfg_c, pass_c))
                        .await;
                let _ = slint::invoke_from_event_loop(move || {
                    let Some(ui) = c_bg.ui_weak.upgrade() else { return };
                    ui.set_login_busy(false);
                    match res {
                        Ok(Ok(info)) => {
                            let _ = credentials::save_password(&cfg.username, &pass);
                            ui.set_password("".into());
                            ui.set_login_error(false);
                            ui.set_login_status(format!("Connesso ({} ms)", info.latency_ms).into());
                            ui.set_logged_in(true);
                            c_bg.refresh_dashboard_and_library();
                        }
                        Ok(Err(e)) => {
                            ui.set_login_error(true);
                            ui.set_login_status(e.user_message(italian).into());
                        }
                        Err(_) => {}
                    }
                });
            });
        });
    }

    {
        let c = ctrl.clone();
        ui.on_logout(move || {
            c.audio.stop();
            credentials::delete_password();
            let _ = c.core.logout();
            if let Some(ui) = c.ui_weak.upgrade() {
                ui.set_logged_in(false);
                ui.set_password("".into());
                ui.set_login_status("".into());
            }
        });
    }

    // --- Navigation & Library Callbacks ---
    {
        let c = ctrl.clone();
        ui.on_navigate_sidebar(move |idx| {
            let Some(ui) = c.ui_weak.upgrade() else { return };
            ui.set_sidebar_nav(idx);
            {
                let mut d = c.data.lock();
                d.nav_history.push(idx);
                d.nav_forward_stack.clear();
            }
            match idx {
                0 => {
                    ui.set_top_section_title("Home".into());
                    ui.set_active_page(0);
                }
                1 => {
                    ui.set_top_section_title(if Theme::get(&ui).get_italian() { "Cerca & Esplora" } else { "Search" }.into());
                    ui.set_active_page(1);
                }
                2 => {
                    let tracks = c.core.get_play_history(100).unwrap_or_default();
                    c.load_collection_into_ui(
                        &ui,
                        "CRONOLOGIA SESSIONI",
                        if Theme::get(&ui).get_italian() { "Ascoltati di recente" } else { "Play History" },
                        "Ultimi brani riprodotti",
                        "history",
                        tracks,
                    );
                }
                3 => {
                    c.refresh_wishlist_ui(&ui);
                    ui.set_top_section_title(if Theme::get(&ui).get_italian() { "Desiderati" } else { "Wishlist" }.into());
                    ui.set_active_page(3);
                }
                4 => {
                    c.refresh_downloads_and_storage_ui(&ui);
                    ui.set_top_section_title("Download Offline".into());
                    ui.set_active_page(4);
                }
                _ => {}
            }
        });
    }

    {
        let c = ctrl.clone();
        ui.on_nav_back(move || {
            let prev_opt = {
                let mut d = c.data.lock();
                if d.nav_history.len() > 1 {
                    let cur = d.nav_history.pop().unwrap();
                    d.nav_forward_stack.push(cur);
                    d.nav_history.last().copied()
                } else {
                    None
                }
            };
            if let Some(prev) = prev_opt {
                if let Some(ui) = c.ui_weak.upgrade() {
                    ui.invoke_navigate_sidebar(prev);
                }
            }
        });
    }

    {
        let c = ctrl.clone();
        ui.on_nav_forward(move || {
            let next_opt = c.data.lock().nav_forward_stack.pop();
            if let Some(nxt) = next_opt {
                if let Some(ui) = c.ui_weak.upgrade() {
                    ui.invoke_navigate_sidebar(nxt);
                }
            }
        });
    }

    {
        let c = ctrl.clone();
        ui.on_toggle_online_mode(move || {
            let Some(ui) = c.ui_weak.upgrade() else { return };
            let next_online = !ui.get_is_online();
            ui.set_is_online(next_online);
            c.core.set_connectivity(next_online, true);
            if !next_online {
                // Immediately show offline playable tracks without blocking errors!
                let offline_tracks = c.core.list_offline_tracks().unwrap_or_default();
                c.load_collection_into_ui(
                    &ui,
                    "MODALITÀ OFFLINE",
                    "Brani Disponibili Offline",
                    "Contenuti scaricati manualmente o presenti nella cache locale su disco",
                    "offline_pin",
                    offline_tracks,
                );
            } else {
                c.refresh_dashboard_and_library();
            }
        });
    }

    {
        let c = ctrl.clone();
        ui.on_sidebar_lib_search(move |q| {
            let Some(ui) = c.ui_weak.upgrade() else { return };
            let ql = q.to_lowercase();
            let (pls, arts) = {
                let d = c.data.lock();
                (d.all_playlists.clone(), d.all_artists.clone())
            };
            let filtered_pl: Vec<UiPlaylist> = pls
                .into_iter()
                .filter(|p| ql.is_empty() || p.name.to_lowercase().contains(&ql))
                .map(|p| UiPlaylist {
                    id: p.id.into(),
                    name: p.name.into(),
                    song_count: p.song_count as i32,
                    duration_str: format!("{} min", p.duration_secs / 60).into(),
                })
                .collect();
            let filtered_ar: Vec<UiArtist> = arts
                .into_iter()
                .filter(|a| ql.is_empty() || a.name.to_lowercase().contains(&ql))
                .map(|a| UiArtist {
                    id: a.id.into(),
                    name: a.name.clone().into(),
                    album_count: a.album_count as i32,
                    initial: a.name.chars().next().unwrap_or('A').to_uppercase().to_string().into(),
                })
                .collect();
            ui.set_playlists(ModelRc::new(VecModel::from(filtered_pl)));
            ui.set_artists(ModelRc::new(VecModel::from(filtered_ar)));
        });
    }

    {
        let c = ctrl.clone();
        ui.on_select_lib_category(move |pill| {
            let Some(ui) = c.ui_weak.upgrade() else { return };
            ui.set_lib_pill(pill);
            match pill {
                0 | 1 | 2 => {
                    ui.set_top_section_title("La tua libreria".into());
                    ui.set_active_page(5);
                }
                3 => {
                    let c_bg = c.clone();
                    c.core.tokio_handle().spawn(async move {
                        let core_c = c_bg.core.clone();
                        let songs = tokio::task::spawn_blocking(move || {
                            core_c.get_songs(250).unwrap_or_default()
                        })
                        .await
                        .unwrap_or_default();
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(ui) = c_bg.ui_weak.upgrade() {
                                c_bg.load_collection_into_ui(
                                    &ui,
                                    "CATALOGO COMPLETO",
                                    "Tutti i brani",
                                    "Libreria sincronizzata con Navidrome",
                                    "music_note",
                                    songs,
                                );
                            }
                        });
                    });
                }
                4 => ui.invoke_open_favorites(),
                _ => {}
            }
        });
    }

    {
        let c = ctrl.clone();
        ui.on_open_favorites(move || {
            let c_bg = c.clone();
            c.core.tokio_handle().spawn(async move {
                let core_c = c_bg.core.clone();
                let st = tokio::task::spawn_blocking(move || core_c.get_starred().ok())
                    .await
                    .ok()
                    .flatten();
                let songs = st.map(|s| s.songs).unwrap_or_default();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = c_bg.ui_weak.upgrade() {
                        ui.set_lib_pill(4);
                        ui.set_favorites_count(songs.len() as i32);
                        c_bg.load_collection_into_ui(
                            &ui,
                            "PLAYLIST SPECIALE • PREFERITI",
                            "Brani preferiti",
                            "Tutti i brani salvati con cuore sul server Navidrome",
                            "favorite",
                            songs,
                        );
                    }
                });
            });
        });
    }

    {
        let c = ctrl.clone();
        ui.on_open_album(move |album_id| {
            let aid = album_id.to_string();
            let c_bg = c.clone();
            c.core.tokio_handle().spawn(async move {
                let core_c = c_bg.core.clone();
                let det = tokio::task::spawn_blocking(move || core_c.get_album_detail(aid).ok())
                    .await
                    .ok()
                    .flatten();
                if let Some(detail) = det {
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = c_bg.ui_weak.upgrade() {
                            c_bg.load_collection_into_ui(
                                &ui,
                                "ALBUM",
                                &detail.album.name,
                                &detail.album.artist,
                                "album",
                                detail.songs,
                            );
                        }
                    });
                }
            });
        });
    }

    {
        let c = ctrl.clone();
        ui.on_play_album(move |album_id| {
            let aid = album_id.to_string();
            let c_bg = c.clone();
            c.core.tokio_handle().spawn(async move {
                let core_c = c_bg.core.clone();
                let det = tokio::task::spawn_blocking(move || core_c.get_album_detail(aid).ok())
                    .await
                    .ok()
                    .flatten();
                if let Some(detail) = det {
                    let _ = slint::invoke_from_event_loop(move || {
                        c_bg.start_queue_playback(detail.songs, 0, false);
                    });
                }
            });
        });
    }

    {
        let c = ctrl.clone();
        ui.on_open_playlist(move |playlist_id| {
            let pid = playlist_id.to_string();
            let c_bg = c.clone();
            c.core.tokio_handle().spawn(async move {
                let core_c = c_bg.core.clone();
                let det =
                    tokio::task::spawn_blocking(move || core_c.get_playlist_detail(pid).ok())
                        .await
                        .ok()
                        .flatten();
                if let Some(detail) = det {
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = c_bg.ui_weak.upgrade() {
                            c_bg.load_collection_into_ui(
                                &ui,
                                "PLAYLIST",
                                &detail.summary.name,
                                &detail.summary.comment.unwrap_or_default(),
                                "queue_music",
                                detail.songs,
                            );
                        }
                    });
                }
            });
        });
    }

    {
        let c = ctrl.clone();
        ui.on_open_artist(move |artist_id| {
            let arid = artist_id.to_string();
            let c_bg = c.clone();
            c.core.tokio_handle().spawn(async move {
                let core_c = c_bg.core.clone();
                let songs_res = tokio::task::spawn_blocking(move || {
                    let detail = core_c.get_artist_detail(arid)?;
                    let mut all_songs = Vec::new();
                    for alb in detail.albums.iter().take(10) {
                        if let Ok(ad) = core_c.get_album_detail(alb.id.clone()) {
                            all_songs.extend(ad.songs);
                        }
                    }
                    Ok::<(String, String, Vec<Track>), navi_core::NaviError>((
                        detail.artist.name,
                        detail.biography.unwrap_or_default(),
                        all_songs,
                    ))
                })
                .await;
                if let Ok(Ok((name, bio, songs))) = songs_res {
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = c_bg.ui_weak.upgrade() {
                            c_bg.load_collection_into_ui(
                                &ui,
                                "ARTISTA",
                                &name,
                                &bio,
                                "person",
                                songs,
                            );
                        }
                    });
                }
            });
        });
    }

    {
        let c = ctrl.clone();
        ui.on_create_playlist(move |name| {
            let n = name.to_string();
            let c_bg = c.clone();
            c.core.tokio_handle().spawn(async move {
                let core_c = c_bg.core.clone();
                let _ =
                    tokio::task::spawn_blocking(move || core_c.create_playlist(n, vec![])).await;
                c_bg.refresh_dashboard_and_library();
            });
        });
    }

    {
        let c = ctrl.clone();
        ui.on_delete_playlist(move |pid| {
            let id = pid.to_string();
            let c_bg = c.clone();
            c.core.tokio_handle().spawn(async move {
                let core_c = c_bg.core.clone();
                let _ = tokio::task::spawn_blocking(move || core_c.delete_playlist(id)).await;
                c_bg.refresh_dashboard_and_library();
            });
        });
    }

    // --- Search & Genre Exploration ---
    {
        let c = ctrl.clone();
        ui.on_submit_search(move |q| {
            let query = q.trim().to_string();
            let Some(ui) = c.ui_weak.upgrade() else { return };
            if query.is_empty() {
                {
                    let mut d = c.data.lock();
                    d.online_search_seq += 1;
                    d.search_result_tracks.clear();
                    d.search_result_albums.clear();
                    d.online_search_tracks.clear();
                    d.online_track_errors.clear();
                }
                ui.set_search_has_queried(false);
                ui.set_online_searching(false);
                ui.set_online_error("".into());
                ui.set_search_albums(ModelRc::new(VecModel::from(Vec::<UiAlbum>::new())));
                ui.set_search_tracks(ModelRc::new(VecModel::from(Vec::<UiTrack>::new())));
                ui.set_online_tracks(ModelRc::new(VecModel::from(Vec::<UiOnlineTrack>::new())));
                return;
            }

            let lossless_only = ui.get_search_lossless_only();
            let italian = Theme::get(&ui).get_italian();
            let seq = {
                let mut d = c.data.lock();
                d.online_search_seq += 1;
                d.online_search_tracks.clear();
                d.online_track_errors.clear();
                d.online_search_seq
            };
            ui.set_search_has_queried(true);
            ui.set_online_searching(true);
            ui.set_online_error("".into());
            ui.set_online_tracks(ModelRc::new(VecModel::from(Vec::<UiOnlineTrack>::new())));

            // 1. Local Navidrome search
            let c_bg = c.clone();
            let q_local = query.clone();
            c.core.tokio_handle().spawn(async move {
                let core_c = c_bg.core.clone();
                let res = tokio::task::spawn_blocking(move || {
                    let sr = core_c.search(q_local)?;
                    let recents = core_c.get_recent_searches().unwrap_or_default();
                    Ok::<_, navi_core::NaviError>((sr, recents))
                })
                .await;

                if let Ok(Ok((mut sr, recents))) = res {
                    if lossless_only {
                        sr.songs.retain(|s| s.is_lossless());
                    }
                    let _ = slint::invoke_from_event_loop(move || {
                        let Some(ui) = c_bg.ui_weak.upgrade() else { return };
                        {
                            let mut d = c_bg.data.lock();
                            if d.online_search_seq != seq {
                                return;
                            }
                            d.search_result_tracks = sr.songs.clone();
                            d.search_result_albums = sr.albums.clone();
                        }
                        let alb_ui: Vec<UiAlbum> =
                            sr.albums.iter().map(|a| c_bg.album_to_ui(a)).collect();
                        let tr_ui: Vec<UiTrack> =
                            sr.songs.iter().map(|t| c_bg.track_to_ui(t)).collect();
                        let rec_ui: Vec<SharedString> =
                            recents.into_iter().map(SharedString::from).collect();
                        ui.set_search_albums(ModelRc::new(VecModel::from(alb_ui)));
                        ui.set_search_tracks(ModelRc::new(VecModel::from(tr_ui)));
                        ui.set_recent_searches(ModelRc::new(VecModel::from(rec_ui)));
                    });
                }
            });

            // 2. Online bridge search in parallel
            let c_on = c.clone();
            let q_online = query;
            c.core.tokio_handle().spawn(async move {
                let core_c = c_on.core.clone();
                let online_res =
                    tokio::task::spawn_blocking(move || core_c.search_online(q_online, 10)).await;

                let _ = slint::invoke_from_event_loop(move || {
                    let Some(ui) = c_on.ui_weak.upgrade() else { return };
                    if c_on.data.lock().online_search_seq != seq {
                        return;
                    }
                    ui.set_online_searching(false);
                    match online_res {
                        Ok(Ok(items)) => {
                            let active_polls: Vec<(String, String, String, String)> = items
                                .iter()
                                .filter_map(|it| {
                                    if matches!(
                                        it.job_status,
                                        BridgeJobStatus::Queued
                                            | BridgeJobStatus::Downloading
                                            | BridgeJobStatus::Scanning
                                    ) {
                                        it.job_id.as_ref().map(|jid| {
                                            (
                                                it.id.clone(),
                                                jid.clone(),
                                                it.title.clone(),
                                                it.artist.clone(),
                                            )
                                        })
                                    } else {
                                        None
                                    }
                                })
                                .collect();
                            c_on.data.lock().online_search_tracks = items;
                            ui.set_online_error("".into());
                            c_on.sync_online_search_ui();
                            for (tid, jid, title, artist) in active_polls {
                                c_on.poll_online_download_job(tid, jid, title, artist);
                            }
                        }
                        Ok(Err(e)) => {
                            ui.set_online_error(e.user_message(italian).into());
                        }
                        Err(_) => {
                            ui.set_online_error(
                                if italian {
                                    "Errore durante la ricerca online."
                                } else {
                                    "Online search failed."
                                }
                                .into(),
                            );
                        }
                    }
                });
            });
        });
    }

    {
        let c = ctrl.clone();
        ui.on_remove_recent_search(move |q| {
            let _ = c.core.remove_recent_search(q.to_string());
            if let Some(ui) = c.ui_weak.upgrade() {
                let rec: Vec<SharedString> = c
                    .core
                    .get_recent_searches()
                    .unwrap_or_default()
                    .into_iter()
                    .map(SharedString::from)
                    .collect();
                ui.set_recent_searches(ModelRc::new(VecModel::from(rec)));
            }
        });
    }

    {
        let c = ctrl.clone();
        ui.on_clear_recent_searches(move || {
            let _ = c.core.clear_recent_searches();
            if let Some(ui) = c.ui_weak.upgrade() {
                ui.set_recent_searches(ModelRc::new(VecModel::from(Vec::<SharedString>::new())));
            }
        });
    }

    {
        let c = ctrl.clone();
        ui.on_select_genre(move |genre_name| {
            let g = genre_name.to_string();
            let c_bg = c.clone();
            c.core.tokio_handle().spawn(async move {
                let core_c = c_bg.core.clone();
                let g_c = g.clone();
                let songs = tokio::task::spawn_blocking(move || {
                    core_c.get_random_songs(80, Some(g_c)).unwrap_or_default()
                })
                .await
                .unwrap_or_default();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = c_bg.ui_weak.upgrade() {
                        c_bg.load_collection_into_ui(
                            &ui,
                            "GENERE",
                            &g,
                            "Selezione per genere dal server Navidrome",
                            "category",
                            songs,
                        );
                    }
                });
            });
        });
    }

    // --- Collection & Quick Playback Callbacks ---
    {
        let c = ctrl.clone();
        ui.on_play_random_mix(move || {
            let c_bg = c.clone();
            c.core.tokio_handle().spawn(async move {
                let core_c = c_bg.core.clone();
                let songs = tokio::task::spawn_blocking(move || {
                    core_c.get_random_songs(40, None).unwrap_or_default()
                })
                .await
                .unwrap_or_default();
                let _ = slint::invoke_from_event_loop(move || {
                    c_bg.start_queue_playback(songs, 0, false);
                });
            });
        });
    }

    {
        let c = ctrl.clone();
        ui.on_play_quick_track(move |idx| {
            let tracks = c.data.lock().quick_tracks.clone();
            c.start_queue_playback(tracks, idx.max(0) as usize, false);
        });
    }

    {
        let c = ctrl.clone();
        ui.on_play_search_track(move |idx| {
            let tracks = c.data.lock().search_result_tracks.clone();
            c.start_queue_playback(tracks, idx.max(0) as usize, false);
        });
    }

    {
        let c = ctrl.clone();
        ui.on_download_search_track(move |idx| {
            let opt = c.data.lock().search_result_tracks.get(idx as usize).cloned();
            if let Some(t) = opt {
                let _ = c.core.enqueue_download_tracks(vec![t], None);
                if let Some(ui) = c.ui_weak.upgrade() {
                    c.refresh_downloads_and_storage_ui(&ui);
                }
            }
        });
    }

    {
        let c = ctrl.clone();
        ui.on_queue_search_track(move |idx| {
            let opt = c.data.lock().search_result_tracks.get(idx as usize).cloned();
            if let Some(t) = opt {
                let (q, cur_i, rm) = {
                    let mut s = c.session.lock();
                    s.original_queue.push(t.clone());
                    s.effective_queue.push(t);
                    (s.effective_queue.clone(), s.current_index, s.repeat_mode)
                };
                c.core.notify_queue_state(q, cur_i.map(|i| i as u32), rm);
                c.sync_player_bar_and_queue_ui();
            }
        });
    }

    {
        let c = ctrl.clone();
        ui.on_add_online_track(move |idx| {
            let opt = {
                let mut d = c.data.lock();
                if let Some(ot) = d.online_search_tracks.get_mut(idx as usize) {
                    if matches!(
                        ot.job_status,
                        BridgeJobStatus::Queued
                            | BridgeJobStatus::Downloading
                            | BridgeJobStatus::Scanning
                    ) {
                        None
                    } else {
                        ot.job_status = BridgeJobStatus::Queued;
                        let cloned = ot.clone();
                        d.online_track_errors.remove(&cloned.id);
                        Some(cloned)
                    }
                } else {
                    None
                }
            };
            let Some(track) = opt else { return };
            c.sync_online_search_ui();

            let italian = c
                .ui_weak
                .upgrade()
                .map(|u| Theme::get(&u).get_italian())
                .unwrap_or(true);
            let c_bg = c.clone();
            c.core.tokio_handle().spawn(async move {
                let core_c = c_bg.core.clone();
                let t_req = track.clone();
                let res =
                    tokio::task::spawn_blocking(move || core_c.enqueue_online_download(t_req))
                        .await;

                match res {
                    Ok(Ok(job)) => {
                        let resolved = if job.status == BridgeJobStatus::Completed {
                            if let Some(mid) = job.matched_track_id.clone() {
                                let core_r = c_bg.core.clone();
                                tokio::task::spawn_blocking(move || {
                                    core_r.get_song_by_id(mid).ok()
                                })
                                .await
                                .ok()
                                .flatten()
                            } else {
                                None
                            }
                        } else {
                            None
                        };

                        let c_ui = c_bg.clone();
                        let tid = track.id.clone();
                        let jid = job.job_id.clone();
                        let j_status = job.status;
                        let j_matched = job.matched_track_id.clone();
                        let t_title = track.title.clone();
                        let t_artist = track.artist.clone();
                        let _ = slint::invoke_from_event_loop(move || {
                            {
                                let mut d = c_ui.data.lock();
                                if let Some(it) =
                                    d.online_search_tracks.iter_mut().find(|x| x.id == tid)
                                {
                                    it.job_id = Some(jid.clone());
                                    it.job_status = j_status;
                                    if let Some(mid) = j_matched {
                                        it.matched_track_id = Some(mid);
                                    }
                                    if j_status == BridgeJobStatus::Completed {
                                        it.already_in_library = true;
                                    }
                                }
                                if let Some(tr) = resolved {
                                    d.online_matched_tracks.insert(tid.clone(), tr);
                                }
                            }
                            c_ui.sync_online_search_ui();
                            if matches!(
                                j_status,
                                BridgeJobStatus::Queued
                                    | BridgeJobStatus::Downloading
                                    | BridgeJobStatus::Scanning
                            ) {
                                c_ui.poll_online_download_job(tid, jid, t_title, t_artist);
                            }
                        });
                    }
                    Ok(Err(e)) => {
                        let msg = e.user_message(italian);
                        let c_ui = c_bg.clone();
                        let tid = track.id.clone();
                        let _ = slint::invoke_from_event_loop(move || {
                            {
                                let mut d = c_ui.data.lock();
                                if let Some(it) =
                                    d.online_search_tracks.iter_mut().find(|x| x.id == tid)
                                {
                                    it.job_status = BridgeJobStatus::Error;
                                }
                                d.online_track_errors.insert(tid, msg);
                            }
                            c_ui.sync_online_search_ui();
                        });
                    }
                    Err(_) => {}
                }
            });
        });
    }

    {
        let c = ctrl.clone();
        ui.on_play_online_track(move |idx| {
            let (cached_track, online_opt) = {
                let d = c.data.lock();
                let ot = d.online_search_tracks.get(idx as usize).cloned();
                let cached = ot
                    .as_ref()
                    .and_then(|o| d.online_matched_tracks.get(&o.id).cloned());
                (cached, ot)
            };
            if let Some(tr) = cached_track {
                c.start_queue_playback(vec![tr], 0, false);
                return;
            }
            let Some(ot) = online_opt else { return };
            let c_bg = c.clone();
            c.core.tokio_handle().spawn(async move {
                let core_c = c_bg.core.clone();
                let mid = ot.matched_track_id.clone();
                let title = ot.title.clone();
                let artist = ot.artist.clone();
                let track_opt = tokio::task::spawn_blocking(move || {
                    if let Some(id) = mid {
                        if let Ok(t) = core_c.get_song_by_id(id) {
                            return Some(t);
                        }
                    }
                    let q = if artist.is_empty() {
                        title
                    } else {
                        format!("{title} {artist}")
                    };
                    core_c.search(q).ok().and_then(|sr| sr.songs.into_iter().next())
                })
                .await
                .ok()
                .flatten();

                if let Some(tr) = track_opt {
                    let c_ui = c_bg.clone();
                    let oid = ot.id.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        c_ui.data.lock().online_matched_tracks.insert(oid, tr.clone());
                        c_ui.start_queue_playback(vec![tr], 0, false);
                    });
                }
            });
        });
    }

    {
        let c = ctrl.clone();
        ui.on_collection_filter_changed(move |f| {
            let Some(ui) = c.ui_weak.upgrade() else { return };
            let fl = f.to_lowercase();
            let src = c.data.lock().collection_source_tracks.clone();
            let filtered: Vec<UiTrack> = src
                .iter()
                .filter(|t| {
                    fl.is_empty()
                        || t.title.to_lowercase().contains(&fl)
                        || t.artist.to_lowercase().contains(&fl)
                        || t.album.to_lowercase().contains(&fl)
                })
                .map(|t| c.track_to_ui(t))
                .collect();
            ui.set_collection_tracks(ModelRc::new(VecModel::from(filtered)));
        });
    }

    {
        let c = ctrl.clone();
        ui.on_collection_play_all(move || {
            let tracks = c.data.lock().collection_source_tracks.clone();
            c.start_queue_playback(tracks, 0, false);
        });
    }

    {
        let c = ctrl.clone();
        ui.on_collection_shuffle_all(move || {
            let tracks = c.data.lock().collection_source_tracks.clone();
            c.start_queue_playback(tracks, 0, true);
        });
    }

    {
        let c = ctrl.clone();
        ui.on_collection_download_all(move || {
            let Some(ui) = c.ui_weak.upgrade() else { return };
            let title = ui.get_collection_title().to_string();
            let tracks = c.data.lock().collection_source_tracks.clone();
            let _ = c.core.enqueue_download_tracks(tracks, Some(title));
            c.refresh_downloads_and_storage_ui(&ui);
        });
    }

    {
        let c = ctrl.clone();
        ui.on_play_collection_track(move |idx| {
            let tracks = c.data.lock().collection_source_tracks.clone();
            c.start_queue_playback(tracks, idx.max(0) as usize, false);
        });
    }

    {
        let c = ctrl.clone();
        ui.on_download_collection_track(move |idx| {
            let opt = c.data.lock().collection_source_tracks.get(idx as usize).cloned();
            if let Some(t) = opt {
                let _ = c.core.enqueue_download_tracks(vec![t], None);
                if let Some(ui) = c.ui_weak.upgrade() {
                    c.refresh_downloads_and_storage_ui(&ui);
                }
            }
        });
    }

    {
        let c = ctrl.clone();
        ui.on_queue_collection_track(move |idx| {
            let opt = c.data.lock().collection_source_tracks.get(idx as usize).cloned();
            if let Some(t) = opt {
                let (q, cur_i, rm) = {
                    let mut s = c.session.lock();
                    s.original_queue.push(t.clone());
                    s.effective_queue.push(t);
                    (s.effective_queue.clone(), s.current_index, s.repeat_mode)
                };
                c.core.notify_queue_state(q, cur_i.map(|i| i as u32), rm);
                c.sync_player_bar_and_queue_ui();
            }
        });
    }

    {
        let c = ctrl.clone();
        ui.on_toggle_track_star(move |tid, starred| {
            let id = tid.to_string();
            let c_bg = c.clone();
            c.core.tokio_handle().spawn(async move {
                let core_c = c_bg.core.clone();
                let id_c = id.clone();
                let _ =
                    tokio::task::spawn_blocking(move || core_c.set_track_starred(id_c, starred))
                        .await;
                let _ = slint::invoke_from_event_loop(move || {
                    {
                        let mut d = c_bg.data.lock();
                        for t in &mut d.collection_source_tracks {
                            if t.id == id {
                                t.starred = starred;
                            }
                        }
                    }
                    {
                        let mut s = c_bg.session.lock();
                        for t in &mut s.effective_queue {
                            if t.id == id {
                                t.starred = starred;
                            }
                        }
                    }
                    c_bg.sync_player_bar_and_queue_ui();
                    if let Some(ui) = c_bg.ui_weak.upgrade() {
                        let f = ui.get_collection_filter();
                        ui.invoke_collection_filter_changed(f);
                    }
                });
            });
        });
    }

    // --- Transport & Queue Edit Callbacks ---
    {
        let c = ctrl.clone();
        ui.on_play_pause(move || {
            c.audio.toggle_play_pause();
            c.sync_player_bar_and_queue_ui();
        });
    }
    {
        let c = ctrl.clone();
        ui.on_prev_track(move || c.previous_track());
    }
    {
        let c = ctrl.clone();
        ui.on_next_track(move || c.advance_track(true, false));
    }
    {
        let c = ctrl.clone();
        ui.on_toggle_shuffle(move || {
            let (orig, cur_track, next_shuf) = {
                let s = c.session.lock();
                let cur = s
                    .current_index
                    .and_then(|i| s.effective_queue.get(i).cloned());
                (s.original_queue.clone(), cur, !s.shuffle)
            };
            if orig.is_empty() {
                if let Some(ui) = c.ui_weak.upgrade() {
                    ui.set_shuffle_on(next_shuf);
                }
                c.session.lock().shuffle = next_shuf;
                return;
            }
            let (q, ci, rm) = {
                let mut s = c.session.lock();
                s.shuffle = next_shuf;
                if next_shuf {
                    let mut eff = orig;
                    if let Some(ref ct) = cur_track {
                        eff.retain(|t| t.id != ct.id);
                        eff.insert(0, ct.clone());
                        s.current_index = Some(0);
                    }
                    s.effective_queue = eff;
                } else {
                    s.effective_queue = orig;
                    if let Some(ref ct) = cur_track {
                        s.current_index = s.effective_queue.iter().position(|t| t.id == ct.id);
                    }
                }
                (s.effective_queue.clone(), s.current_index, s.repeat_mode)
            };
            // Re-run 3-track prefetch planner cancelling obsolete tasks!
            c.core.notify_queue_state(q, ci.map(|i| i as u32), rm);
            if let Some(ui) = c.ui_weak.upgrade() {
                ui.set_shuffle_on(next_shuf);
            }
            c.sync_player_bar_and_queue_ui();
        });
    }
    {
        let c = ctrl.clone();
        ui.on_cycle_repeat(move || {
            let (next_rm, code, q, ci) = {
                let mut s = c.session.lock();
                let (rm, code) = match s.repeat_mode {
                    RepeatMode::Off => (RepeatMode::All, 1),
                    RepeatMode::All => (RepeatMode::One, 2),
                    RepeatMode::One => (RepeatMode::Off, 0),
                };
                s.repeat_mode = rm;
                (rm, code, s.effective_queue.clone(), s.current_index)
            };
            c.core.notify_queue_state(q, ci.map(|i| i as u32), next_rm);
            if let Some(ui) = c.ui_weak.upgrade() {
                ui.set_repeat_mode(code);
            }
        });
    }
    {
        let c = ctrl.clone();
        ui.on_seek_ratio(move |ratio| {
            let dur_s = {
                let dm = c.audio.duration_ms();
                if dm > 0 {
                    (dm as f64) / 1000.0
                } else {
                    let s = c.session.lock();
                    s.current_index
                        .and_then(|i| s.effective_queue.get(i))
                        .map(|t| t.duration_secs as f64)
                        .unwrap_or(0.0)
                }
            };
            if dur_s > 0.0 {
                c.audio.seek_seconds(dur_s * (ratio as f64));
            }
        });
    }
    {
        let c = ctrl.clone();
        ui.on_volume_changed(move |v| {
            c.audio.set_muted(false);
            c.audio.set_volume(v);
            if let Some(ui) = c.ui_weak.upgrade() {
                ui.set_muted(false);
                ui.set_volume(v);
            }
        });
    }
    {
        let c = ctrl.clone();
        ui.on_toggle_mute(move || {
            let next_m = !c.audio.is_muted();
            c.audio.set_muted(next_m);
            if let Some(ui) = c.ui_weak.upgrade() {
                ui.set_muted(next_m);
            }
        });
    }
    {
        let c = ctrl.clone();
        ui.on_jump_queue(move |idx| {
            {
                let mut s = c.session.lock();
                if (idx as usize) < s.effective_queue.len() {
                    s.current_index = Some(idx as usize);
                }
            }
            c.load_and_play_current_index(false);
        });
    }
    {
        let c = ctrl.clone();
        ui.on_move_queue(move |idx, delta| {
            let (q, ci, rm) = {
                let mut s = c.session.lock();
                let len = s.effective_queue.len() as i32;
                let target = idx + delta;
                if idx >= 0 && idx < len && target >= 0 && target < len {
                    s.effective_queue.swap(idx as usize, target as usize);
                    if s.current_index == Some(idx as usize) {
                        s.current_index = Some(target as usize);
                    } else if s.current_index == Some(target as usize) {
                        s.current_index = Some(idx as usize);
                    }
                }
                (s.effective_queue.clone(), s.current_index, s.repeat_mode)
            };
            c.core.notify_queue_state(q, ci.map(|i| i as u32), rm);
            c.sync_player_bar_and_queue_ui();
        });
    }
    {
        let c = ctrl.clone();
        ui.on_remove_queue(move |idx| {
            let (q, ci, rm) = {
                let mut s = c.session.lock();
                let u = idx as usize;
                if u < s.effective_queue.len() {
                    s.effective_queue.remove(u);
                    if let Some(cur) = s.current_index {
                        if u < cur {
                            s.current_index = Some(cur - 1);
                        } else if u == cur {
                            s.current_index = if s.effective_queue.is_empty() {
                                None
                            } else {
                                Some(cur.min(s.effective_queue.len() - 1))
                            };
                        }
                    }
                }
                (s.effective_queue.clone(), s.current_index, s.repeat_mode)
            };
            c.core.notify_queue_state(q, ci.map(|i| i as u32), rm);
            c.sync_player_bar_and_queue_ui();
        });
    }

    // --- 10-Band Equalizer Callbacks (Real-Time, Persistent) ---
    let persist_eq = Rc::new({
        let c = ctrl.clone();
        move |ui: &MainWindow| {
            let bands_model = ui.get_eq_bands();
            use slint::Model;
            let gains: Vec<f32> = (0..10)
                .map(|i| bands_model.row_data(i).unwrap_or(0.0))
                .collect();
            let settings = EqSettings {
                enabled: ui.get_eq_enabled(),
                preamp_db: ui.get_eq_preamp(),
                gains_db: gains,
                active_preset_id: ui.get_active_preset_id().to_string(),
            };
            let _ = c.core.update_eq_settings(settings);
        }
    });

    {
        let c = ctrl.clone();
        let p = persist_eq.clone();
        ui.on_eq_toggled(move |enabled| {
            if let Some(ui) = c.ui_weak.upgrade() {
                ui.set_eq_enabled(enabled);
                p(&ui);
            }
        });
    }
    {
        let c = ctrl.clone();
        let p = persist_eq.clone();
        ui.on_eq_reset(move || {
            if let Some(ui) = c.ui_weak.upgrade() {
                ui.set_eq_preamp(0.0);
                ui.set_active_preset_id("flat".into());
                ui.set_eq_bands(ModelRc::new(VecModel::from(vec![0.0_f32; 10])));
                p(&ui);
            }
        });
    }
    {
        let c = ctrl.clone();
        let p = persist_eq.clone();
        ui.on_eq_preset_selected(move |pid| {
            if let Some(ui) = c.ui_weak.upgrade() {
                if let Ok(presets) = c.core.get_eq_presets() {
                    if let Some(found) = presets.into_iter().find(|pr| pr.id == pid.as_str()) {
                        ui.set_eq_enabled(true);
                        ui.set_eq_preamp(found.preamp_db);
                        ui.set_active_preset_id(found.id.into());
                        ui.set_eq_bands(ModelRc::new(VecModel::from(found.gains_db)));
                        p(&ui);
                    }
                }
            }
        });
    }
    {
        let c = ctrl.clone();
        let p = persist_eq.clone();
        ui.on_eq_preamp_changed(move |v| {
            if let Some(ui) = c.ui_weak.upgrade() {
                ui.set_eq_preamp(v);
                p(&ui);
            }
        });
    }
    {
        let c = ctrl.clone();
        let p = persist_eq.clone();
        ui.on_eq_band_changed(move |idx, val| {
            if let Some(ui) = c.ui_weak.upgrade() {
                use slint::Model;
                let cur = ui.get_eq_bands();
                let mut vec: Vec<f32> = (0..10).map(|i| cur.row_data(i).unwrap_or(0.0)).collect();
                if (idx as usize) < vec.len() {
                    vec[idx as usize] = val;
                }
                ui.set_active_preset_id("custom".into());
                ui.set_eq_bands(ModelRc::new(VecModel::from(vec)));
                p(&ui);
            }
        });
    }
    {
        let c = ctrl.clone();
        let p = persist_eq.clone();
        ui.on_save_custom_eq_preset(move |name| {
            if let Some(ui) = c.ui_weak.upgrade() {
                use slint::Model;
                let cur = ui.get_eq_bands();
                let gains: Vec<f32> = (0..10).map(|i| cur.row_data(i).unwrap_or(0.0)).collect();
                let id = format!(
                    "custom_{}",
                    navi_core::cache::sanitize_filename(&name.to_lowercase())
                );
                let preset = EqPreset {
                    id: id.clone(),
                    name: name.to_string(),
                    preamp_db: ui.get_eq_preamp(),
                    gains_db: gains,
                    is_builtin: false,
                };
                let _ = c.core.save_custom_eq_preset(preset);
                ui.set_active_preset_id(id.into());
                c.refresh_eq_presets_ui(&ui);
                p(&ui);
            }
        });
    }
    {
        let c = ctrl.clone();
        ui.on_delete_custom_eq_preset(move |pid| {
            let _ = c.core.delete_custom_eq_preset(pid.to_string());
            if let Some(ui) = c.ui_weak.upgrade() {
                ui.invoke_eq_reset();
                c.refresh_eq_presets_ui(&ui);
            }
        });
    }

    // --- Downloads, Wishlist & Settings Callbacks ---
    {
        let c = ctrl.clone();
        ui.on_pick_download_folder(move || {
            if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                if let Some(ui) = c.ui_weak.upgrade() {
                    ui.set_downloads_dir(folder.to_string_lossy().to_string().into());
                    ui.invoke_save_settings();
                }
            }
        });
    }
    {
        let c = ctrl.clone();
        ui.on_pause_download(move |tid| {
            let _ = c.core.pause_download(tid.to_string());
            if let Some(ui) = c.ui_weak.upgrade() {
                c.refresh_downloads_and_storage_ui(&ui);
            }
        });
    }
    {
        let c = ctrl.clone();
        ui.on_resume_download(move |tid| {
            let _ = c.core.resume_download(tid.to_string());
            if let Some(ui) = c.ui_weak.upgrade() {
                c.refresh_downloads_and_storage_ui(&ui);
            }
        });
    }
    {
        let c = ctrl.clone();
        ui.on_cancel_download(move |tid| {
            let _ = c.core.cancel_download(tid.to_string());
            if let Some(ui) = c.ui_weak.upgrade() {
                c.refresh_downloads_and_storage_ui(&ui);
            }
        });
    }
    {
        let c = ctrl.clone();
        ui.on_delete_download(move |tid| {
            let _ = c.core.delete_offline_download(tid.to_string());
            if let Some(ui) = c.ui_weak.upgrade() {
                c.refresh_downloads_and_storage_ui(&ui);
            }
        });
    }
    {
        let c = ctrl.clone();
        ui.on_play_downloaded_track(move |tid| {
            if let Ok(Some(t)) = c.core.database().get_cached_track(&tid) {
                c.start_queue_playback(vec![t], 0, false);
            }
        });
    }

    {
        let c = ctrl.clone();
        ui.on_add_wishlist(move |title, artist| {
            let _ = c
                .core
                .add_wishlist_item(title.to_string(), artist.to_string(), "Brano/Album".into(), "".into());
            if let Some(ui) = c.ui_weak.upgrade() {
                c.refresh_wishlist_ui(&ui);
            }
            ui_check_wishlist_async(c.clone());
        });
    }
    {
        let c = ctrl.clone();
        ui.on_remove_wishlist(move |id| {
            let _ = c.core.remove_wishlist_item(id as i64);
            if let Some(ui) = c.ui_weak.upgrade() {
                c.refresh_wishlist_ui(&ui);
            }
        });
    }
    {
        let c = ctrl.clone();
        ui.on_check_wishlist_navidrome(move || {
            ui_check_wishlist_async(c.clone());
        });
    }
    {
        let c = ctrl.clone();
        ui.on_open_wishlist_match(move |tid, aid| {
            if !tid.is_empty() {
                if let Ok(Some(t)) = c.core.database().get_cached_track(&tid) {
                    c.start_queue_playback(vec![t], 0, false);
                    return;
                }
            }
            if !aid.is_empty() {
                if let Some(ui) = c.ui_weak.upgrade() {
                    ui.invoke_open_album(aid);
                }
            }
        });
    }

    {
        let c = ctrl.clone();
        ui.on_save_settings(move || {
            let Some(ui) = c.ui_weak.upgrade() else { return };
            let quality = match ui.get_stream_quality_idx() {
                1 => AudioQualityPreset::High320,
                2 => AudioQualityPreset::Auto192,
                _ => AudioQualityPreset::LosslessOriginal,
            };
            let settings = AppSettings {
                stream_quality: quality,
                download_quality: quality,
                download_original_file: ui.get_original_flac(),
                cache_limit_mb: (ui.get_cache_limit_mb().max(128)) as u64,
                download_dir: ui.get_downloads_dir().to_string(),
                wifi_only: ui.get_wifi_only(),
                replay_gain: true,
                prefetch_enabled: ui.get_prefetch_enabled(),
                crossfade_secs: (ui.get_crossfade_secs().clamp(0, 12)) as u32,
                theme: if Theme::get(&ui).get_oled_mode() {
                    ThemeVariant::OledPureDark
                } else {
                    ThemeVariant::CyberGlass
                },
                language: if Theme::get(&ui).get_italian() {
                    AppLanguage::Italian
                } else {
                    AppLanguage::English
                },
            };
            c.audio.set_crossfade_secs(settings.crossfade_secs);
            let _ = c.core.save_app_settings(settings);
            c.refresh_downloads_and_storage_ui(&ui);
        });
    }

    {
        let c = ctrl.clone();
        ui.on_clear_cache(move || {
            let _ = c.core.clear_temporary_cache();
            if let Some(ui) = c.ui_weak.upgrade() {
                c.refresh_downloads_and_storage_ui(&ui);
            }
        });
    }

    // Optional CLI local file playback (`--play-file <path> [--mute]`) for direct local file opening & profiling
    {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let mut play_path: Option<std::path::PathBuf> = None;
        let mut start_muted = false;
        let mut idx = 0;
        while idx < args.len() {
            match args[idx].as_str() {
                "--play-file" => {
                    if let Some(p) = args.get(idx + 1) {
                        play_path = Some(std::path::PathBuf::from(p));
                        idx += 1;
                    }
                }
                "--mute" => {
                    start_muted = true;
                }
                _ => {}
            }
            idx += 1;
        }
        if let Some(path) = play_path {
            if path.exists() {
                if start_muted {
                    ctrl.audio.set_muted(true);
                    ui.set_muted(true);
                }
                ui.invoke_eq_preset_selected("rock".into());
                ui.set_logged_in(true);
                ui.set_has_track(true);
                let title = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "Local Audio".into());
                let ext = path
                    .extension()
                    .map(|e| e.to_string_lossy().to_lowercase());
                let badge = ext.as_deref().unwrap_or("PCM").to_ascii_uppercase();
                ui.set_current_track(UiTrack {
                    id: "local_cli".into(),
                    title: title.into(),
                    artist: "Local File • 10-Band EQ".into(),
                    artist_id: "".into(),
                    album: "MusicFlow Benchmark".into(),
                    album_id: "".into(),
                    duration_str: "0:20".into(),
                    duration_secs: 20,
                    badge: badge.into(),
                    starred: false,
                    is_local: true,
                    cover_image: Image::default(),
                    has_cover: false,
                });
                ctrl.audio.load_and_play(AudioSourceSpec::LocalFile {
                    path,
                    hint_ext: ext,
                });
                ui.set_is_playing(true);
            }
        }
    }

    ui.run()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};

    #[test]
    fn test_software_renderer_cyber_glass_views() {
        let win = MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer);
        win.set_size(slint::PhysicalSize::new(1360, 860));

        struct TestPlatform(Rc<MinimalSoftwareWindow>);
        impl slint::platform::Platform for TestPlatform {
            fn create_window_adapter(
                &self,
            ) -> Result<Rc<dyn slint::platform::WindowAdapter>, slint::PlatformError> {
                Ok(self.0.clone())
            }
        }
        let _ = slint::platform::set_platform(Box::new(TestPlatform(win.clone())));

        let ui = MainWindow::new().expect("create MainWindow");
        ui.window().set_size(slint::PhysicalSize::new(1360, 860));

        // 1. Render Login view
        let mut pixels = vec![slint::Rgb8Pixel::new(0, 0, 0); 1360 * 860];
        ui.set_logged_in(false);
        win.request_redraw();
        let drew_login = win.draw_if_needed(|renderer| {
            renderer.render(&mut pixels, 1360);
        });
        assert!(drew_login, "software renderer should draw login view");
        let non_black_login = pixels
            .iter()
            .filter(|p| p.r > 25 || p.g > 25 || p.b > 35)
            .count();
        assert!(
            non_black_login > 50_000,
            "login view must render Cyber-Glass cards and controls"
        );

        if let Ok(dir) = std::env::var("MUSICFLOW_RENDER_SNAPSHOT_DIR") {
            let mut rgb_bytes = Vec::with_capacity(pixels.len() * 3);
            for p in &pixels {
                rgb_bytes.extend_from_slice(&[p.r, p.g, p.b]);
            }
            let out = std::path::Path::new(&dir).join("windows_login.png");
            let _ = image::save_buffer(out, &rgb_bytes, 1360, 860, image::ColorType::Rgb8);
        }

        // 2. Render Logged-in Cyber-Glass Home + Right 320px Equalizer Drawer + Player Bar
        ui.set_logged_in(true);
        ui.set_active_page(0);
        ui.set_drawer_open(true);
        ui.set_drawer_tab(2); // 10-band EQ tab in 320px drawer
        ui.set_eq_enabled(true);
        ui.set_eq_bands(ModelRc::new(VecModel::from(vec![
            4.5_f32, 3.5, 1.5, -1.0, -1.5, 1.0, 3.0, 4.0, 4.5, 4.5,
        ])));
        ui.set_has_track(true);
        ui.set_is_playing(true);
        ui.set_current_track(UiTrack {
            id: "1".into(),
            title: "Midnight City".into(),
            artist: "M83 • Hurry Up, We're Dreaming".into(),
            artist_id: "ar1".into(),
            album: "Hurry Up, We're Dreaming".into(),
            album_id: "al1".into(),
            duration_str: "04:03".into(),
            duration_secs: 243,
            badge: "FLAC • 96kHz".into(),
            starred: true,
            is_local: true,
            cover_image: Image::default(),
            has_cover: false,
        });
        ui.set_playback_progress(0.42);
        ui.set_elapsed_text("01:42".into());
        ui.set_duration_text("04:03".into());
        win.request_redraw();
        let drew_shell = win.draw_if_needed(|renderer| {
            renderer.render(&mut pixels, 1360);
        });
        assert!(drew_shell, "software renderer should draw Cyber-Glass desktop shell");

        // Verify presence of #9D4EDD / #E0B6FF primary purple accents in rendered framebuffer
        let purple_accent_pixels = pixels
            .iter()
            .filter(|p| p.r > 130 && p.b > 180 && (p.b as i32 - p.g as i32) > 60)
            .count();
        assert!(
            purple_accent_pixels > 2_000,
            "desktop shell must render primary #9D4EDD/#E0B6FF pills and accents"
        );

        if let Ok(dir) = std::env::var("MUSICFLOW_RENDER_SNAPSHOT_DIR") {
            let mut rgb_bytes = Vec::with_capacity(pixels.len() * 3);
            for p in &pixels {
                rgb_bytes.extend_from_slice(&[p.r, p.g, p.b]);
            }
            let out = std::path::Path::new(&dir).join("windows_home_eq.png");
            let _ = image::save_buffer(out, &rgb_bytes, 1360, 860, image::ColorType::Rgb8);
        }

        // 3. Regression test: post-login population of tracks & albums WITH `cover_art: Some(...)`
        //    through `AppController::track_to_ui` and `album_to_ui` must NEVER self-deadlock `data.lock()`,
        //    and rendering populated carousels/lists must succeed cleanly.
        let temp_appdata = std::env::temp_dir().join("musicflow_win_regression_test");
        let _ = std::fs::create_dir_all(&temp_appdata);
        let core = NaviCoreRuntime::new(temp_appdata.to_string_lossy().to_string())
            .expect("init NaviCoreRuntime");
        let audio = Arc::new(WindowsAudioEngine::new_headless());
        let ctrl = Arc::new(AppController {
            core,
            audio,
            smtc: None,
            session: Mutex::new(PlaybackSession::default()),
            data: Mutex::new(UiDataCache::default()),
            cover_semaphore: Arc::new(Semaphore::new(4)),
            ui_weak: ui.as_weak(),
        });

        let sample_tracks: Vec<Track> = (0..6)
            .map(|i| Track {
                id: format!("trk-{i}"),
                title: format!("Track {i}"),
                artist: "Test Artist".into(),
                artist_id: Some("art-1".into()),
                album: "Test Album".into(),
                album_id: Some("alb-1".into()),
                cover_art: Some(format!("cov-trk-{i}")),
                duration_secs: 210,
                bit_rate: Some(980),
                bit_depth: Some(24),
                sampling_rate: Some(96_000),
                suffix: Some("flac".into()),
                content_type: Some("audio/flac".into()),
                size_bytes: Some(24_000_000),
                track_number: Some(i + 1),
                disc_number: Some(1),
                year: Some(2025),
                genre: Some("Electronic".into()),
                starred: i % 2 == 0,
                created: None,
            })
            .collect();

        let sample_albums: Vec<Album> = (0..12)
            .map(|i| Album {
                id: format!("alb-{i}"),
                name: format!("Album {i}"),
                artist: "Test Artist".into(),
                artist_id: Some("art-1".into()),
                cover_art: Some(format!("cov-alb-{i}")),
                song_count: 10,
                duration_secs: 2400,
                year: Some(2024),
                genre: Some("Electronic".into()),
                starred: false,
                created: None,
            })
            .collect();

        let ui_tracks: Vec<UiTrack> = sample_tracks.iter().map(|t| ctrl.track_to_ui(t)).collect();
        let ui_albums: Vec<UiAlbum> = sample_albums.iter().map(|a| ctrl.album_to_ui(a)).collect();
        assert_eq!(ui_tracks.len(), 6);
        assert_eq!(ui_albums.len(), 12);

        ui.set_quick_tracks(ModelRc::new(VecModel::from(ui_tracks)));
        ui.set_recent_albums(ModelRc::new(VecModel::from(ui_albums.clone())));
        ui.set_newest_albums(ModelRc::new(VecModel::from(ui_albums)));
        win.request_redraw();
        let drew_populated = win.draw_if_needed(|renderer| {
            renderer.render(&mut pixels, 1360);
        });
        assert!(drew_populated, "populated post-login HomeView must render cleanly");
        let _ = std::fs::remove_dir_all(&temp_appdata);
    }
}

fn ui_check_wishlist_async(c: Arc<AppController>) {
    let rt = c.core.tokio_handle().clone();
    rt.spawn(async move {
        let core_c = c.core.clone();
        let _ = tokio::task::spawn_blocking(move || core_c.refresh_wishlist_availability()).await;
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = c.ui_weak.upgrade() {
                c.refresh_wishlist_ui(&ui);
            }
        });
    });
}
