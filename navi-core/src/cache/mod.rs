use crate::db::NaviDatabase;
use crate::error::{NaviError, NaviResult};
use parking_lot::{Condvar, Mutex};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// Manages on-disk audio & cover caches with strict LRU eviction.
///
/// Invariant:
/// - Tracks manually downloaded offline (stored in `downloads_dir` / `downloads` table)
///   and tracks currently in use (`pinned_tracks`: active playback + prefetch window)
///   are NEVER deleted by cache eviction or cache clearing.
#[derive(Clone)]
pub struct DiskCacheManager {
    db: NaviDatabase,
    audio_cache_dir: PathBuf,
    cover_cache_dir: PathBuf,
    max_bytes: Arc<AtomicU64>,
    pinned_tracks: Arc<Mutex<HashSet<String>>>,
    active_progressive: Arc<Mutex<std::collections::HashMap<String, Arc<ProgressiveStreamHandle>>>>,
}

impl DiskCacheManager {
    pub fn new(db: NaviDatabase, base_cache_dir: impl AsRef<Path>, max_bytes: u64) -> NaviResult<Self> {
        let audio_cache_dir = base_cache_dir.as_ref().join("audio");
        let cover_cache_dir = base_cache_dir.as_ref().join("covers");
        fs::create_dir_all(&audio_cache_dir)?;
        fs::create_dir_all(&cover_cache_dir)?;

        Ok(Self {
            db,
            audio_cache_dir,
            cover_cache_dir,
            max_bytes: Arc::new(AtomicU64::new(max_bytes)),
            pinned_tracks: Arc::new(Mutex::new(HashSet::new())),
            active_progressive: Arc::new(Mutex::new(std::collections::HashMap::new())),
        })
    }

    pub fn audio_cache_dir(&self) -> &Path {
        &self.audio_cache_dir
    }

    pub fn cover_cache_dir(&self) -> &Path {
        &self.cover_cache_dir
    }

    pub fn set_max_bytes(&self, max_bytes: u64) -> NaviResult<()> {
        self.max_bytes.store(max_bytes, Ordering::SeqCst);
        let _ = self.evict_lru_if_needed()?;
        Ok(())
    }

    pub fn max_bytes(&self) -> u64 {
        self.max_bytes.load(Ordering::SeqCst)
    }

    /// Updates the set of currently active/protected track IDs (e.g. currently playing + prefetch window).
    pub fn set_pinned_tracks(&self, ids: impl IntoIterator<Item = String>) {
        let mut guard = self.pinned_tracks.lock();
        guard.clear();
        guard.extend(ids);
    }

    pub fn pin_track(&self, track_id: &str) {
        self.pinned_tracks.lock().insert(track_id.to_string());
    }

    pub fn unpin_track(&self, track_id: &str) {
        self.pinned_tracks.lock().remove(track_id);
    }

    /// Returns the local path if `track_id` is either manually downloaded offline OR in the LRU disk cache.
    pub fn resolve_local_audio(&self, track_id: &str) -> NaviResult<Option<PathBuf>> {
        if let Some(dl_path) = self.db.get_completed_download_path(track_id)? {
            return Ok(Some(PathBuf::from(dl_path)));
        }
        if let Some(cache_path) = self.db.touch_audio_cache_entry(track_id)? {
            return Ok(Some(PathBuf::from(cache_path)));
        }
        Ok(None)
    }

    /// Returns the union of all offline-downloaded and disk-cached track IDs.
    pub fn all_local_or_cached_ids(&self) -> NaviResult<HashSet<String>> {
        let mut set: HashSet<String> = self.db.list_completed_download_ids()?.into_iter().collect();
        for entry in self.db.list_audio_cache_lru()? {
            if Path::new(&entry.file_path).exists() {
                set.insert(entry.track_id);
            }
        }
        Ok(set)
    }

    pub fn target_cache_file_path(&self, track_id: &str, ext: &str) -> PathBuf {
        let safe_id = sanitize_filename(track_id);
        let clean_ext = ext.trim_start_matches('.').to_ascii_lowercase();
        let suffix = if clean_ext.is_empty() { "audio" } else { &clean_ext };
        self.audio_cache_dir.join(format!("{safe_id}.{suffix}"))
    }

    /// Stores complete audio bytes into the LRU cache atomically (`.part` -> final) and runs LRU eviction.
    pub fn store_audio_bytes(
        &self,
        track_id: &str,
        ext: &str,
        bytes: &[u8],
    ) -> NaviResult<PathBuf> {
        let final_path = self.target_cache_file_path(track_id, ext);
        let part_path = final_path.with_extension("part");
        {
            let mut f = File::create(&part_path)?;
            f.write_all(bytes)?;
            f.flush()?;
        }
        fs::rename(&part_path, &final_path)?;
        let path_str = final_path.to_string_lossy().to_string();
        self.db
            .upsert_audio_cache_entry(track_id, &path_str, bytes.len() as u64)?;
        let _ = self.evict_lru_if_needed()?;
        Ok(final_path)
    }

    /// Commits an already-written temporary `.part` file into the LRU cache.
    pub fn commit_part_file(
        &self,
        track_id: &str,
        part_path: &Path,
        final_path: &Path,
    ) -> NaviResult<u64> {
        let meta = fs::metadata(part_path)?;
        let len = meta.len();
        if len == 0 {
            let _ = fs::remove_file(part_path);
            return Err(NaviError::Io("Empty audio stream".into()));
        }
        if final_path.exists() {
            let _ = fs::remove_file(final_path);
        }
        fs::rename(part_path, final_path)?;
        let path_str = final_path.to_string_lossy().to_string();
        self.db.upsert_audio_cache_entry(track_id, &path_str, len)?;
        let _ = self.evict_lru_if_needed()?;
        Ok(len)
    }

    /// Evicts least-recently-used cache entries until `total_bytes <= max_bytes`.
    /// Never removes pinned/in-use tracks or manual offline downloads.
    /// Returns the list of evicted track IDs.
    pub fn evict_lru_if_needed(&self) -> NaviResult<Vec<String>> {
        let limit = self.max_bytes.load(Ordering::SeqCst);
        let entries = self.db.list_audio_cache_lru()?;
        let mut total: u64 = entries.iter().map(|e| e.size_bytes).sum();
        if total <= limit {
            return Ok(vec![]);
        }

        let pinned = self.pinned_tracks.lock().clone();
        let downloaded: HashSet<String> =
            self.db.list_completed_download_ids()?.into_iter().collect();

        let mut evicted = Vec::new();
        for entry in entries {
            if total <= limit {
                break;
            }
            if pinned.contains(&entry.track_id) || downloaded.contains(&entry.track_id) {
                continue;
            }
            let p = Path::new(&entry.file_path);
            if p.exists() {
                let _ = fs::remove_file(p);
            }
            self.db.delete_audio_cache_entry(&entry.track_id)?;
            total = total.saturating_sub(entry.size_bytes);
            evicted.push(entry.track_id);
        }

        Ok(evicted)
    }

    /// Clears non-pinned temporary audio & cover caches while preserving all manual offline downloads.
    pub fn clear_cache_preserving_downloads_and_in_use(&self) -> NaviResult<u64> {
        let pinned = self.pinned_tracks.lock().clone();
        let downloaded: HashSet<String> =
            self.db.list_completed_download_ids()?.into_iter().collect();

        let mut freed_bytes = 0u64;
        for entry in self.db.list_audio_cache_lru()? {
            if pinned.contains(&entry.track_id) || downloaded.contains(&entry.track_id) {
                continue;
            }
            let p = Path::new(&entry.file_path);
            if p.exists() {
                let _ = fs::remove_file(p);
            }
            self.db.delete_audio_cache_entry(&entry.track_id)?;
            freed_bytes += entry.size_bytes;
        }
        Ok(freed_bytes)
    }

    pub fn register_progressive(
        &self,
        track_id: &str,
        handle: Arc<ProgressiveStreamHandle>,
    ) {
        self.active_progressive
            .lock()
            .insert(track_id.to_string(), handle);
    }

    pub fn get_progressive(&self, track_id: &str) -> Option<Arc<ProgressiveStreamHandle>> {
        self.active_progressive.lock().get(track_id).cloned()
    }

    pub fn unregister_progressive(&self, track_id: &str) {
        self.active_progressive.lock().remove(track_id);
    }
}

#[derive(Debug)]
struct ProgressiveProgress {
    written_bytes: u64,
    expected_total: Option<u64>,
    completed: bool,
    failed_error: Option<String>,
}

/// Coordinates simultaneous disk-cache writing and decoder reading for the currently playing track.
/// Because HTTP streaming buffers to disk at full network throughput, even if connectivity drops
/// mid-playback, any already-buffered bytes (typically the entire song within 1-3 seconds)
/// play seamlessly to completion without interruption!
pub struct ProgressiveStreamHandle {
    backing_path: PathBuf,
    final_path: PathBuf,
    state: Mutex<ProgressiveProgress>,
    cvar: Condvar,
}

impl ProgressiveStreamHandle {
    pub fn create(part_path: PathBuf, final_path: PathBuf, expected_total: Option<u64>) -> NaviResult<Arc<Self>> {
        let _ = File::create(&part_path)?;
        Ok(Arc::new(Self {
            backing_path: part_path,
            final_path,
            state: Mutex::new(ProgressiveProgress {
                written_bytes: 0,
                expected_total,
                completed: false,
                failed_error: None,
            }),
            cvar: Condvar::new(),
        }))
    }

    pub fn notify_bytes_appended(&self, new_total_written: u64) {
        let mut st = self.state.lock();
        st.written_bytes = new_total_written;
        self.cvar.notify_all();
    }

    pub fn mark_completed(&self, final_size: u64) {
        let mut st = self.state.lock();
        st.written_bytes = final_size;
        st.expected_total = Some(final_size);
        st.completed = true;
        self.cvar.notify_all();
    }

    pub fn mark_failed(&self, err: String) {
        let mut st = self.state.lock();
        st.failed_error = Some(err);
        st.completed = true;
        self.cvar.notify_all();
    }

    pub fn readable_path(&self) -> PathBuf {
        let st = self.state.lock();
        if st.completed && st.failed_error.is_none() && self.final_path.exists() {
            self.final_path.clone()
        } else {
            self.backing_path.clone()
        }
    }

    pub fn open_reader(self: &Arc<Self>) -> NaviResult<ProgressiveFileReader> {
        let path = self.readable_path();
        let file = File::open(path)?;
        Ok(ProgressiveFileReader {
            handle: Arc::clone(self),
            file,
            pos: 0,
        })
    }
}

/// Implements `Read + Seek + Send + Sync` (compatible with `symphonia::core::io::MediaSource`
/// and HTTP localhost range streaming) over a progressively downloading cache file.
pub struct ProgressiveFileReader {
    handle: Arc<ProgressiveStreamHandle>,
    file: File,
    pos: u64,
}

impl ProgressiveFileReader {
    pub fn byte_len(&self) -> Option<u64> {
        self.handle.state.lock().expected_total
    }

    pub fn is_completed(&self) -> bool {
        self.handle.state.lock().completed
    }
}

impl Read for ProgressiveFileReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        {
            let mut st = self.handle.state.lock();
            while st.written_bytes <= self.pos && !st.completed {
                self.handle.cvar.wait(&mut st);
            }
            if st.written_bytes <= self.pos && st.completed {
                return Ok(0); // Clean EOF (even if network dropped after partial/full download, plays all buffered audio cleanly)
            }
        }

        // Re-open final_path transparently if atomic rename occurred
        self.file.seek(SeekFrom::Start(self.pos))?;
        let n = self.file.read(buf)?;
        if n == 0 {
            let final_p = &self.handle.final_path;
            if final_p.exists() {
                self.file = File::open(final_p)?;
                self.file.seek(SeekFrom::Start(self.pos))?;
                let n2 = self.file.read(buf)?;
                self.pos += n2 as u64;
                return Ok(n2);
            }
        }
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for ProgressiveFileReader {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        let target: i64 = match pos {
            SeekFrom::Start(offset) => offset as i64,
            SeekFrom::Current(delta) => (self.pos as i64) + delta,
            SeekFrom::End(delta) => {
                let st = self.handle.state.lock();
                let end = st.expected_total.unwrap_or(st.written_bytes) as i64;
                end + delta
            }
        };
        if target < 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Negative seek position",
            ));
        }
        let target_u64 = target as u64;
        {
            let mut st = self.handle.state.lock();
            while st.written_bytes < target_u64 && !st.completed {
                self.handle.cvar.wait(&mut st);
            }
            let clamped = target_u64.min(st.written_bytes);
            self.pos = clamped;
        }
        Ok(self.pos)
    }
}

pub fn sanitize_filename(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Track;
    use tempfile::tempdir;

    fn dummy_track(id: &str) -> Track {
        Track {
            id: id.into(),
            title: format!("Title {id}"),
            artist: "Artist".into(),
            artist_id: None,
            album: "Album".into(),
            album_id: None,
            cover_art: None,
            duration_secs: 180,
            bit_rate: Some(900),
            bit_depth: Some(24),
            sampling_rate: Some(96_000),
            suffix: Some("flac".into()),
            content_type: Some("audio/flac".into()),
            size_bytes: Some(1000),
            track_number: Some(1),
            disc_number: Some(1),
            year: Some(2025),
            genre: Some("Trap".into()),
            starred: false,
            created: None,
        }
    }

    #[test]
    fn test_lru_eviction_never_deletes_pinned_or_downloaded_tracks() {
        let dir = tempdir().unwrap();
        let db = NaviDatabase::open(dir.path().join("navi.db")).unwrap();
        // Limit cache to 2500 bytes (each entry below is 1000 bytes -> max 2 entries)
        let cache = DiskCacheManager::new(db.clone(), dir.path().join("cache"), 2500).unwrap();

        // Mark track "dl1" as a completed manual offline download
        let dl_file = dir.path().join("dl1.flac");
        fs::write(&dl_file, vec![7u8; 1000]).unwrap();
        db.enqueue_download(&dummy_track("dl1"), None).unwrap();
        db.update_download_progress(
            "dl1",
             crate::models::DownloadStatus::Completed,
            1000,
            1000,
            Some(dl_file.to_str().unwrap()),
            None,
            0,
        )
        .unwrap();

        // Pin "c1" as currently playing!
        cache.pin_track("c1");

        // Store c1 (1000B), c2 (1000B) -> total 2000B <= 2500B
        cache.store_audio_bytes("c1", "flac", &vec![1u8; 1000]).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        cache.store_audio_bytes("c2", "flac", &vec![2u8; 1000]).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));

        // Now store c3 (1000B) -> total 3000B > 2500B!
        // Even though c1 is older than c2, c1 is PINNED (in-use), so c2 MUST be evicted instead!
        cache.store_audio_bytes("c3", "flac", &vec![3u8; 1000]).unwrap();

        assert!(cache.resolve_local_audio("c1").unwrap().is_some(), "Pinned track c1 must NOT be evicted");
        assert!(cache.resolve_local_audio("c2").unwrap().is_none(), "Oldest unpinned track c2 MUST be evicted");
        assert!(cache.resolve_local_audio("c3").unwrap().is_some(), "Newest track c3 must remain");
        assert!(cache.resolve_local_audio("dl1").unwrap().is_some(), "Manual download dl1 must NEVER be evicted");
    }
}
