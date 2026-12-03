use crate::dsp::builtin_eq_presets;
use crate::error::NaviResult;
use crate::models::{
    Album, AppSettings, Artist, DownloadItem, DownloadStatus, EqPreset, EqSettings,
    PlaylistSummary, ServerConfig, StorageStats, Track, WishlistItem, WishlistStatus,
};
use parking_lot::Mutex;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Clone)]
pub struct NaviDatabase {
    conn: Arc<Mutex<Connection>>,
    db_path: PathBuf,
}

#[derive(Clone, Debug)]
pub struct CacheEntryRow {
    pub track_id: String,
    pub file_path: String,
    pub size_bytes: u64,
    pub last_accessed_ms: i64,
}

impl NaviDatabase {
    pub fn open(path: impl AsRef<Path>) -> NaviResult<Self> {
        let db_path = path.as_ref().to_path_buf();
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(&db_path)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             PRAGMA temp_store = MEMORY;",
        )?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
            db_path,
        };
        db.init_schema()?;
        Ok(db)
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    fn init_schema(&self) -> NaviResult<()> {
        let conn = self.conn.lock();
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS kv_store (
                key TEXT PRIMARY KEY,
                value_json TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS tracks (
                id TEXT PRIMARY KEY,
                json_data TEXT NOT NULL,
                starred INTEGER NOT NULL DEFAULT 0,
                updated_ms INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS albums (
                id TEXT PRIMARY KEY,
                json_data TEXT NOT NULL,
                starred INTEGER NOT NULL DEFAULT 0,
                updated_ms INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS artists (
                id TEXT PRIMARY KEY,
                json_data TEXT NOT NULL,
                starred INTEGER NOT NULL DEFAULT 0,
                updated_ms INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS playlists (
                id TEXT PRIMARY KEY,
                summary_json TEXT NOT NULL,
                songs_json TEXT,
                updated_ms INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS custom_eq_presets (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                preamp_db REAL NOT NULL,
                gains_json TEXT NOT NULL,
                created_ms INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS downloads (
                track_id TEXT PRIMARY KEY,
                track_json TEXT NOT NULL,
                group_name TEXT,
                status TEXT NOT NULL,
                bytes_downloaded INTEGER NOT NULL DEFAULT 0,
                total_bytes INTEGER NOT NULL DEFAULT 0,
                local_path TEXT,
                error_message TEXT,
                retry_count INTEGER NOT NULL DEFAULT 0,
                queue_order INTEGER NOT NULL,
                updated_ms INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS audio_cache (
                track_id TEXT PRIMARY KEY,
                file_path TEXT NOT NULL,
                size_bytes INTEGER NOT NULL,
                created_ms INTEGER NOT NULL,
                last_accessed_ms INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS cover_cache (
                cache_key TEXT PRIMARY KEY,
                file_path TEXT NOT NULL,
                size_bytes INTEGER NOT NULL,
                last_accessed_ms INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS play_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                track_id TEXT NOT NULL,
                track_json TEXT NOT NULL,
                played_at_ms INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS recent_searches (
                query TEXT PRIMARY KEY,
                searched_at_ms INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS wishlist (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                title TEXT NOT NULL,
                artist TEXT NOT NULL,
                item_kind TEXT NOT NULL,
                notes TEXT NOT NULL DEFAULT '',
                status TEXT NOT NULL DEFAULT 'pending',
                matched_track_id TEXT,
                matched_album_id TEXT,
                matched_quality TEXT,
                created_at_ms INTEGER NOT NULL,
                checked_at_ms INTEGER
            );",
        )?;
        Ok(())
    }

    // --- KV Settings & Server Config (no plaintext password!) ---

    pub fn save_server_config(&self, cfg: &ServerConfig) -> NaviResult<()> {
        let json = serde_json::to_string(cfg).unwrap_or_default();
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO kv_store (key, value_json) VALUES ('server_config', ?1)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json",
            params![json],
        )?;
        Ok(())
    }

    pub fn load_server_config(&self) -> NaviResult<Option<ServerConfig>> {
        let conn = self.conn.lock();
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM kv_store WHERE key = 'server_config'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        Ok(raw.and_then(|s| serde_json::from_str(&s).ok()))
    }

    pub fn clear_server_config(&self) -> NaviResult<()> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM kv_store WHERE key = 'server_config'", [])?;
        Ok(())
    }

    pub fn save_app_settings(&self, settings: &AppSettings) -> NaviResult<()> {
        let json = serde_json::to_string(settings).unwrap_or_default();
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO kv_store (key, value_json) VALUES ('app_settings', ?1)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json",
            params![json],
        )?;
        Ok(())
    }

    pub fn load_app_settings(&self) -> NaviResult<AppSettings> {
        let conn = self.conn.lock();
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM kv_store WHERE key = 'app_settings'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        Ok(raw
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default())
    }

    // --- Equalizer Settings & Custom Presets ---

    pub fn save_eq_settings(&self, eq: &EqSettings) -> NaviResult<()> {
        let json = serde_json::to_string(eq).unwrap_or_default();
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO kv_store (key, value_json) VALUES ('eq_settings', ?1)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json",
            params![json],
        )?;
        Ok(())
    }

    pub fn load_eq_settings(&self) -> NaviResult<EqSettings> {
        let conn = self.conn.lock();
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM kv_store WHERE key = 'eq_settings'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        Ok(raw
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| EqSettings {
                enabled: false,
                preamp_db: 0.0,
                gains_db: vec![0.0; 10],
                active_preset_id: "flat".into(),
            }))
    }

    pub fn list_eq_presets(&self) -> NaviResult<Vec<EqPreset>> {
        let mut presets = builtin_eq_presets();
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, name, preamp_db, gains_json FROM custom_eq_presets ORDER BY created_ms ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            let id: String = r.get(0)?;
            let name: String = r.get(1)?;
            let preamp_db: f32 = r.get(2)?;
            let gains_json: String = r.get(3)?;
            let gains_db: Vec<f32> =
                serde_json::from_str(&gains_json).unwrap_or_else(|_| vec![0.0; 10]);
            Ok(EqPreset {
                id,
                name,
                preamp_db,
                gains_db,
                is_builtin: false,
            })
        })?;
        for row in rows {
            presets.push(row?);
        }
        Ok(presets)
    }

    pub fn save_custom_eq_preset(&self, preset: &EqPreset) -> NaviResult<()> {
        let gains_json = serde_json::to_string(&preset.gains_db).unwrap_or_else(|_| "[]".into());
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO custom_eq_presets (id, name, preamp_db, gains_json, created_ms)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               preamp_db = excluded.preamp_db,
               gains_json = excluded.gains_json",
            params![
                preset.id,
                preset.name,
                preset.preamp_db,
                gains_json,
                now_epoch_ms()
            ],
        )?;
        Ok(())
    }

    pub fn delete_custom_eq_preset(&self, preset_id: &str) -> NaviResult<()> {
        let conn = self.conn.lock();
        conn.execute(
            "DELETE FROM custom_eq_presets WHERE id = ?1",
            params![preset_id],
        )?;
        Ok(())
    }

    // --- Catalog Metadata Cache (for instant launch & Offline Mode) ---

    pub fn upsert_tracks(&self, tracks: &[Track]) -> NaviResult<()> {
        let now = now_epoch_ms();
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO tracks (id, json_data, starred, updated_ms)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(id) DO UPDATE SET
                   json_data = excluded.json_data,
                   starred = excluded.starred,
                   updated_ms = excluded.updated_ms",
            )?;
            for t in tracks {
                if let Ok(json) = serde_json::to_string(t) {
                    stmt.execute(params![t.id, json, i32::from(t.starred), now])?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn get_cached_track(&self, track_id: &str) -> NaviResult<Option<Track>> {
        let conn = self.conn.lock();
        let raw: Option<String> = conn
            .query_row(
                "SELECT json_data FROM tracks WHERE id = ?1",
                params![track_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(raw.and_then(|s| serde_json::from_str(&s).ok()))
    }

    pub fn list_cached_tracks(&self, limit: u32) -> NaviResult<Vec<Track>> {
        let conn = self.conn.lock();
        let mut stmt =
            conn.prepare("SELECT json_data FROM tracks ORDER BY updated_ms DESC LIMIT ?1")?;
        let rows = stmt.query_map(params![limit], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            if let Ok(t) = serde_json::from_str::<Track>(&row?) {
                out.push(t);
            }
        }
        Ok(out)
    }

    pub fn list_offline_playable_tracks(&self) -> NaviResult<Vec<Track>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT t.json_data FROM tracks t
             WHERE EXISTS (
                 SELECT 1 FROM downloads d WHERE d.track_id = t.id AND d.status = 'Completed'
             ) OR EXISTS (
                 SELECT 1 FROM audio_cache c WHERE c.track_id = t.id
             )
             ORDER BY t.updated_ms DESC",
        )?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            if let Ok(t) = serde_json::from_str::<Track>(&row?) {
                out.push(t);
            }
        }
        // Also include completed downloads whose track_json is in downloads table
        if out.is_empty() {
            let mut dstmt = conn.prepare(
                "SELECT track_json FROM downloads WHERE status = 'Completed' ORDER BY updated_ms DESC",
            )?;
            let drows = dstmt.query_map([], |r| r.get::<_, String>(0))?;
            for row in drows {
                if let Ok(t) = serde_json::from_str::<Track>(&row?) {
                    out.push(t);
                }
            }
        }
        Ok(out)
    }

    pub fn upsert_albums(&self, albums: &[Album]) -> NaviResult<()> {
        let now = now_epoch_ms();
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO albums (id, json_data, starred, updated_ms)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(id) DO UPDATE SET
                   json_data = excluded.json_data,
                   starred = excluded.starred,
                   updated_ms = excluded.updated_ms",
            )?;
            for a in albums {
                if let Ok(json) = serde_json::to_string(a) {
                    stmt.execute(params![a.id, json, i32::from(a.starred), now])?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn list_cached_albums(&self, limit: u32) -> NaviResult<Vec<Album>> {
        let conn = self.conn.lock();
        let mut stmt =
            conn.prepare("SELECT json_data FROM albums ORDER BY updated_ms DESC LIMIT ?1")?;
        let rows = stmt.query_map(params![limit], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            if let Ok(a) = serde_json::from_str::<Album>(&row?) {
                out.push(a);
            }
        }
        Ok(out)
    }

    pub fn upsert_artists(&self, artists: &[Artist]) -> NaviResult<()> {
        let now = now_epoch_ms();
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO artists (id, json_data, starred, updated_ms)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(id) DO UPDATE SET
                   json_data = excluded.json_data,
                   starred = excluded.starred,
                   updated_ms = excluded.updated_ms",
            )?;
            for a in artists {
                if let Ok(json) = serde_json::to_string(a) {
                    stmt.execute(params![a.id, json, i32::from(a.starred), now])?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn list_cached_artists(&self) -> NaviResult<Vec<Artist>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare("SELECT json_data FROM artists ORDER BY id ASC")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            if let Ok(a) = serde_json::from_str::<Artist>(&row?) {
                out.push(a);
            }
        }
        Ok(out)
    }

    pub fn upsert_playlists(&self, playlists: &[PlaylistSummary]) -> NaviResult<()> {
        let now = now_epoch_ms();
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO playlists (id, summary_json, updated_ms)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(id) DO UPDATE SET
                   summary_json = excluded.summary_json,
                   updated_ms = excluded.updated_ms",
            )?;
            for p in playlists {
                if let Ok(json) = serde_json::to_string(p) {
                    stmt.execute(params![p.id, json, now])?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn list_cached_playlists(&self) -> NaviResult<Vec<PlaylistSummary>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare("SELECT summary_json FROM playlists ORDER BY updated_ms DESC")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            if let Ok(p) = serde_json::from_str::<PlaylistSummary>(&row?) {
                out.push(p);
            }
        }
        Ok(out)
    }

    // --- History & Recent Searches ---

    pub fn record_play_history(&self, track: &Track) -> NaviResult<()> {
        let json = serde_json::to_string(track).unwrap_or_default();
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO play_history (track_id, track_json, played_at_ms) VALUES (?1, ?2, ?3)",
            params![track.id, json, now_epoch_ms()],
        )?;
        // Keep bounded history (last 200 plays)
        conn.execute(
            "DELETE FROM play_history WHERE id NOT IN (
                SELECT id FROM play_history ORDER BY played_at_ms DESC LIMIT 200
            )",
            [],
        )?;
        Ok(())
    }

    pub fn list_play_history(&self, limit: u32) -> NaviResult<Vec<Track>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT track_json FROM play_history GROUP BY track_id ORDER BY MAX(played_at_ms) DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            if let Ok(t) = serde_json::from_str::<Track>(&row?) {
                out.push(t);
            }
        }
        Ok(out)
    }

    pub fn add_recent_search(&self, query: &str) -> NaviResult<()> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO recent_searches (query, searched_at_ms) VALUES (?1, ?2)
             ON CONFLICT(query) DO UPDATE SET searched_at_ms = excluded.searched_at_ms",
            params![trimmed, now_epoch_ms()],
        )?;
        Ok(())
    }

    pub fn list_recent_searches(&self, limit: u32) -> NaviResult<Vec<String>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT query FROM recent_searches ORDER BY searched_at_ms DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn remove_recent_search(&self, query: &str) -> NaviResult<()> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM recent_searches WHERE query = ?1", params![query])?;
        Ok(())
    }

    pub fn clear_recent_searches(&self) -> NaviResult<()> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM recent_searches", [])?;
        Ok(())
    }

    // --- Downloads Persistence ---

    pub fn enqueue_download(&self, track: &Track, group_name: Option<&str>) -> NaviResult<()> {
        let json = serde_json::to_string(track).unwrap_or_default();
        let now = now_epoch_ms();
        let conn = self.conn.lock();
        let max_order: i64 = conn
            .query_row(
                "SELECT COALESCE(MAX(queue_order), 0) FROM downloads",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        conn.execute(
            "INSERT INTO downloads (
                track_id, track_json, group_name, status, bytes_downloaded, total_bytes,
                local_path, error_message, retry_count, queue_order, updated_ms
             ) VALUES (?1, ?2, ?3, 'Queued', 0, ?4, NULL, NULL, 0, ?5, ?6)
             ON CONFLICT(track_id) DO UPDATE SET
                status = CASE WHEN downloads.status = 'Completed' THEN 'Completed' ELSE 'Queued' END,
                error_message = NULL,
                retry_count = 0,
                updated_ms = excluded.updated_ms",
            params![
                track.id,
                json,
                group_name,
                track.size_bytes.unwrap_or(0) as i64,
                max_order + 1,
                now
            ],
        )?;
        Ok(())
    }

    pub fn update_download_progress(
        &self,
        track_id: &str,
        status: DownloadStatus,
        bytes_downloaded: u64,
        total_bytes: u64,
        local_path: Option<&str>,
        error_message: Option<&str>,
        retry_count: u32,
    ) -> NaviResult<()> {
        let status_str = status_to_str(status);
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE downloads SET
                status = ?2,
                bytes_downloaded = ?3,
                total_bytes = CASE WHEN ?4 > 0 THEN ?4 ELSE total_bytes END,
                local_path = COALESCE(?5, local_path),
                error_message = ?6,
                retry_count = ?7,
                updated_ms = ?8
             WHERE track_id = ?1",
            params![
                track_id,
                status_str,
                bytes_downloaded as i64,
                total_bytes as i64,
                local_path,
                error_message,
                retry_count,
                now_epoch_ms()
            ],
        )?;
        Ok(())
    }

    pub fn set_download_status(&self, track_id: &str, status: DownloadStatus) -> NaviResult<()> {
        let status_str = status_to_str(status);
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE downloads SET status = ?2, updated_ms = ?3 WHERE track_id = ?1",
            params![track_id, status_str, now_epoch_ms()],
        )?;
        Ok(())
    }

    pub fn remove_download_record(&self, track_id: &str) -> NaviResult<Option<String>> {
        let conn = self.conn.lock();
        let local_path: Option<String> = conn
            .query_row(
                "SELECT local_path FROM downloads WHERE track_id = ?1",
                params![track_id],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        conn.execute("DELETE FROM downloads WHERE track_id = ?1", params![track_id])?;
        Ok(local_path)
    }

    pub fn next_queued_download(&self) -> NaviResult<Option<DownloadItem>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT track_id, track_json, group_name, status, bytes_downloaded, total_bytes,
                    local_path, error_message, retry_count, updated_ms
             FROM downloads
             WHERE status = 'Queued'
             ORDER BY queue_order ASC
             LIMIT 1",
        )?;
        let mut rows = stmt.query_map([], map_download_row)?;
        match rows.next() {
            Some(r) => Ok(Some(r?)),
            None => Ok(None),
        }
    }

    pub fn get_download_item(&self, track_id: &str) -> NaviResult<Option<DownloadItem>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT track_id, track_json, group_name, status, bytes_downloaded, total_bytes,
                    local_path, error_message, retry_count, updated_ms
             FROM downloads
             WHERE track_id = ?1",
        )?;
        let mut rows = stmt.query_map(params![track_id], map_download_row)?;
        match rows.next() {
            Some(r) => Ok(Some(r?)),
            None => Ok(None),
        }
    }

    pub fn list_downloads(&self) -> NaviResult<Vec<DownloadItem>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT track_id, track_json, group_name, status, bytes_downloaded, total_bytes,
                    local_path, error_message, retry_count, updated_ms
             FROM downloads
             ORDER BY queue_order ASC",
        )?;
        let rows = stmt.query_map([], map_download_row)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn get_completed_download_path(&self, track_id: &str) -> NaviResult<Option<String>> {
        let conn = self.conn.lock();
        let path: Option<String> = conn
            .query_row(
                "SELECT local_path FROM downloads WHERE track_id = ?1 AND status = 'Completed'",
                params![track_id],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        Ok(path.filter(|p| Path::new(p).exists()))
    }

    pub fn list_completed_download_ids(&self) -> NaviResult<Vec<String>> {
        let conn = self.conn.lock();
        let mut stmt =
            conn.prepare("SELECT track_id, local_path FROM downloads WHERE status = 'Completed'")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)))?;
        let mut out = Vec::new();
        for r in rows {
            let (id, path) = r?;
            if path.as_deref().map(|p| Path::new(p).exists()).unwrap_or(false) {
                out.push(id);
            }
        }
        Ok(out)
    }

    // --- Audio LRU Cache Table ---

    pub fn upsert_audio_cache_entry(
        &self,
        track_id: &str,
        file_path: &str,
        size_bytes: u64,
    ) -> NaviResult<()> {
        let now = now_epoch_ms();
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO audio_cache (track_id, file_path, size_bytes, created_ms, last_accessed_ms)
             VALUES (?1, ?2, ?3, ?4, ?4)
             ON CONFLICT(track_id) DO UPDATE SET
                file_path = excluded.file_path,
                size_bytes = excluded.size_bytes,
                last_accessed_ms = excluded.last_accessed_ms",
            params![track_id, file_path, size_bytes as i64, now],
        )?;
        Ok(())
    }

    pub fn touch_audio_cache_entry(&self, track_id: &str) -> NaviResult<Option<String>> {
        let now = now_epoch_ms();
        let conn = self.conn.lock();
        let path: Option<String> = conn
            .query_row(
                "SELECT file_path FROM audio_cache WHERE track_id = ?1",
                params![track_id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(ref p) = path {
            if Path::new(p).exists() {
                conn.execute(
                    "UPDATE audio_cache SET last_accessed_ms = ?2 WHERE track_id = ?1",
                    params![track_id, now],
                )?;
                return Ok(Some(p.clone()));
            } else {
                conn.execute(
                    "DELETE FROM audio_cache WHERE track_id = ?1",
                    params![track_id],
                )?;
            }
        }
        Ok(None)
    }

    pub fn list_audio_cache_lru(&self) -> NaviResult<Vec<CacheEntryRow>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT track_id, file_path, size_bytes, last_accessed_ms
             FROM audio_cache
             ORDER BY last_accessed_ms ASC, created_ms ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(CacheEntryRow {
                track_id: r.get(0)?,
                file_path: r.get(1)?,
                size_bytes: r.get::<_, i64>(2)?.max(0) as u64,
                last_accessed_ms: r.get(3)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn delete_audio_cache_entry(&self, track_id: &str) -> NaviResult<()> {
        let conn = self.conn.lock();
        conn.execute(
            "DELETE FROM audio_cache WHERE track_id = ?1",
            params![track_id],
        )?;
        Ok(())
    }

    // --- Cover Art Cache ---

    pub fn upsert_cover_cache(&self, key: &str, file_path: &str, size_bytes: u64) -> NaviResult<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO cover_cache (cache_key, file_path, size_bytes, last_accessed_ms)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(cache_key) DO UPDATE SET
                file_path = excluded.file_path,
                size_bytes = excluded.size_bytes,
                last_accessed_ms = excluded.last_accessed_ms",
            params![key, file_path, size_bytes as i64, now_epoch_ms()],
        )?;
        Ok(())
    }

    pub fn get_cover_cache_path(&self, key: &str) -> NaviResult<Option<String>> {
        let conn = self.conn.lock();
        let path: Option<String> = conn
            .query_row(
                "SELECT file_path FROM cover_cache WHERE cache_key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(p) = path {
            if Path::new(&p).exists() {
                return Ok(Some(p));
            }
            conn.execute("DELETE FROM cover_cache WHERE cache_key = ?1", params![key])?;
        }
        Ok(None)
    }

    pub fn storage_stats(&self, cache_limit_bytes: u64) -> NaviResult<StorageStats> {
        let conn = self.conn.lock();
        let (cache_used, cached_count): (i64, i64) = conn.query_row(
            "SELECT COALESCE(SUM(size_bytes), 0), COUNT(*) FROM audio_cache",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let cover_used: i64 = conn.query_row(
            "SELECT COALESCE(SUM(size_bytes), 0) FROM cover_cache",
            [],
            |r| r.get(0),
        )?;
        let (dl_used, dl_count): (i64, i64) = conn.query_row(
            "SELECT COALESCE(SUM(bytes_downloaded), 0), COUNT(*) FROM downloads WHERE status = 'Completed'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(StorageStats {
            cache_used_bytes: cache_used.max(0) as u64,
            cache_limit_bytes,
            cover_cache_bytes: cover_used.max(0) as u64,
            offline_downloads_bytes: dl_used.max(0) as u64,
            cached_tracks_count: cached_count.max(0) as u32,
            offline_tracks_count: dl_count.max(0) as u32,
        })
    }

    // --- Wishlist ("Desiderati" local Navidrome availability tracker) ---

    pub fn add_wishlist_item(
        &self,
        title: &str,
        artist: &str,
        item_kind: &str,
        notes: &str,
    ) -> NaviResult<i64> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO wishlist (title, artist, item_kind, notes, status, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, 'pending', ?5)",
            params![title.trim(), artist.trim(), item_kind.trim(), notes.trim(), now_epoch_ms()],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn update_wishlist_match(
        &self,
        id: i64,
        matched_track_id: Option<&str>,
        matched_album_id: Option<&str>,
        matched_quality: Option<&str>,
    ) -> NaviResult<()> {
        let status = if matched_track_id.is_some() || matched_album_id.is_some() {
            "available"
        } else {
            "pending"
        };
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE wishlist SET
                status = ?2,
                matched_track_id = ?3,
                matched_album_id = ?4,
                matched_quality = ?5,
                checked_at_ms = ?6
             WHERE id = ?1",
            params![
                id,
                status,
                matched_track_id,
                matched_album_id,
                matched_quality,
                now_epoch_ms()
            ],
        )?;
        Ok(())
    }

    pub fn delete_wishlist_item(&self, id: i64) -> NaviResult<()> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM wishlist WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn list_wishlist(&self) -> NaviResult<Vec<WishlistItem>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, title, artist, item_kind, notes, status,
                    matched_track_id, matched_album_id, matched_quality,
                    created_at_ms, checked_at_ms
             FROM wishlist
             ORDER BY CASE WHEN status = 'available' THEN 0 ELSE 1 END, created_at_ms DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            let status_s: String = r.get(5)?;
            Ok(WishlistItem {
                id: r.get(0)?,
                title: r.get(1)?,
                artist: r.get(2)?,
                item_kind: r.get(3)?,
                notes: r.get(4)?,
                status: if status_s == "available" {
                    WishlistStatus::AvailableOnServer
                } else {
                    WishlistStatus::PendingOnServer
                },
                matched_track_id: r.get(6)?,
                matched_album_id: r.get(7)?,
                matched_quality: r.get(8)?,
                created_at_ms: r.get(9)?,
                checked_at_ms: r.get(10)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }
}

fn status_to_str(s: DownloadStatus) -> &'static str {
    match s {
        DownloadStatus::Queued => "Queued",
        DownloadStatus::Downloading => "Downloading",
        DownloadStatus::Paused => "Paused",
        DownloadStatus::Completed => "Completed",
        DownloadStatus::Failed => "Failed",
        DownloadStatus::Cancelled => "Cancelled",
    }
}

fn str_to_status(s: &str) -> DownloadStatus {
    match s {
        "Downloading" => DownloadStatus::Downloading,
        "Paused" => DownloadStatus::Paused,
        "Completed" => DownloadStatus::Completed,
        "Failed" => DownloadStatus::Failed,
        "Cancelled" => DownloadStatus::Cancelled,
        _ => DownloadStatus::Queued,
    }
}

fn map_download_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<DownloadItem> {
    let track_id: String = r.get(0)?;
    let track_json: String = r.get(1)?;
    let track: Track = serde_json::from_str(&track_json).unwrap_or(Track {
        id: track_id.clone(),
        title: track_id.clone(),
        artist: String::new(),
        artist_id: None,
        album: String::new(),
        album_id: None,
        cover_art: None,
        duration_secs: 0,
        bit_rate: None,
        bit_depth: None,
        sampling_rate: None,
        suffix: None,
        content_type: None,
        size_bytes: None,
        track_number: None,
        disc_number: None,
        year: None,
        genre: None,
        starred: false,
        created: None,
    });
    let status_s: String = r.get(3)?;
    Ok(DownloadItem {
        track_id,
        track,
        group_name: r.get(2)?,
        status: str_to_status(&status_s),
        bytes_downloaded: r.get::<_, i64>(4)?.max(0) as u64,
        total_bytes: r.get::<_, i64>(5)?.max(0) as u64,
        local_path: r.get(6)?,
        error_message: r.get(7)?,
        retry_count: r.get(8)?,
        updated_at_ms: r.get(9)?,
    })
}
