use crate::error::{NaviError, NaviResult};
use crate::models::{
    Album, AlbumDetail, AlbumListType, Artist, ArtistDetail, AudioQualityPreset, GenreItem,
    LyricLine, PlaylistDetail, PlaylistSummary, SearchResults, ServerConfig, ServerPingInfo,
    StarredItems, Track, TrackLyrics,
};
use crate::subsonic::auth::SubsonicCredentials;
use crate::subsonic::dto::{SongDto, SubsonicBody, SubsonicEnvelope};
use std::sync::Once;
use std::time::{Duration, Instant};
use url::Url;

static RUSTLS_INIT: Once = Once::new();

pub fn ensure_rustls_provider() {
    RUSTLS_INIT.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

#[derive(Clone)]
pub struct SubsonicClient {
    base_url: Url,
    creds: SubsonicCredentials,
    accept_invalid_certs: bool,
    api_http: reqwest::Client,
    stream_http: reqwest::Client,
}

impl SubsonicClient {
    pub fn new(config: &ServerConfig, password: &str) -> NaviResult<Self> {
        ensure_rustls_provider();

        let trimmed = config.base_url.trim().trim_end_matches('/');
        if trimmed.is_empty() {
            return Err(NaviError::InvalidUrl("Empty server URL".into()));
        }
        let parsed = Url::parse(&format!("{trimmed}/"))?;
        match parsed.scheme() {
            "http" | "https" => {}
            other => {
                return Err(NaviError::InvalidUrl(format!(
                    "Unsupported URL scheme: {other}"
                )));
            }
        }

        let api_http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(20))
            .danger_accept_invalid_certs(config.accept_invalid_certs)
            .pool_idle_timeout(Duration::from_secs(60))
            .user_agent("MusicFlow/1.0")
            .build()
            .map_err(NaviError::from_reqwest)?;

        // Separate streaming client without total body timeout so long lossless FLAC files never time out mid-stream
        let stream_http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .read_timeout(Duration::from_secs(25))
            .danger_accept_invalid_certs(config.accept_invalid_certs)
            .pool_idle_timeout(Duration::from_secs(60))
            .user_agent("MusicFlow/1.0")
            .build()
            .map_err(NaviError::from_reqwest)?;

        Ok(Self {
            base_url: parsed,
            creds: SubsonicCredentials::new(config.username.trim(), password),
            accept_invalid_certs: config.accept_invalid_certs,
            api_http,
            stream_http,
        })
    }

    pub fn accept_invalid_certs(&self) -> bool {
        self.accept_invalid_certs
    }

    pub fn base_url(&self) -> &Url {
        &self.base_url
    }

    pub fn auth_query_pairs(&self) -> Vec<(String, String)> {
        self.creds.auth_query_pairs()
    }

    pub fn api_http_client(&self) -> &reqwest::Client {
        &self.api_http
    }

    pub fn stream_http_client(&self) -> &reqwest::Client {
        &self.stream_http
    }

    /// Builds a full `/rest/<endpoint>.view` URL with fresh token+salt authentication parameters.
    pub fn build_endpoint_url(
        &self,
        endpoint: &str,
        extra_params: &[(&str, String)],
    ) -> NaviResult<Url> {
        let clean = endpoint.trim_start_matches('/').trim_end_matches(".view");
        let mut url = self.base_url.join(&format!("rest/{clean}.view"))?;
        {
            let mut qp = url.query_pairs_mut();
            for (k, v) in self.creds.auth_query_pairs() {
                qp.append_pair(&k, &v);
            }
            for (k, v) in extra_params {
                qp.append_pair(k, v);
            }
        }
        Ok(url)
    }

    /// Executes a JSON Subsonic request with bounded exponential backoff on transient failures.
    async fn request_json(
        &self,
        endpoint: &str,
        extra_params: &[(&str, String)],
        max_attempts: usize,
    ) -> NaviResult<SubsonicBody> {
        let attempts = max_attempts.max(1);
        let backoffs_ms = [150u64, 450, 1100];
        let mut last_err: Option<NaviError> = None;

        for attempt in 0..attempts {
            // Re-generate fresh salt+token on every attempt
            let url = self.build_endpoint_url(endpoint, extra_params)?;
            match self.api_http.get(url).send().await {
                Ok(resp) => {
                    let status = resp.status();
                    if status.is_server_error() && attempt + 1 < attempts {
                        last_err = Some(NaviError::Network(format!("HTTP {status}")));
                    } else if !status.is_success() {
                        return Err(NaviError::Network(format!("HTTP status {status}")));
                    } else {
                        let envelope: SubsonicEnvelope =
                            resp.json().await.map_err(NaviError::from_reqwest)?;
                        let body = envelope.response;
                        if body.status.eq_ignore_ascii_case("ok") {
                            return Ok(body);
                        }
                        if let Some(api_err) = body.error {
                            if api_err.code == 40 || api_err.code == 41 {
                                return Err(NaviError::AuthFailed(api_err.message));
                            }
                            return Err(NaviError::SubsonicApi {
                                code: api_err.code,
                                message: api_err.message,
                            });
                        }
                        return Err(NaviError::SubsonicApi {
                            code: 0,
                            message: "Unknown Subsonic response status".into(),
                        });
                    }
                }
                Err(req_err) => {
                    let classified = NaviError::from_reqwest(req_err);
                    if !classified.is_retryable() || attempt + 1 >= attempts {
                        return Err(classified);
                    }
                    last_err = Some(classified);
                }
            }

            let wait = backoffs_ms
                .get(attempt)
                .copied()
                .unwrap_or(1200);
            tokio::time::sleep(Duration::from_millis(wait)).await;
        }

        Err(last_err.unwrap_or_else(|| NaviError::Network("Request failed".into())))
    }

    pub async fn ping(&self) -> NaviResult<ServerPingInfo> {
        let started = Instant::now();
        let body = self.request_json("ping", &[], 2).await?;
        let latency_ms = started.elapsed().as_millis() as u64;
        Ok(ServerPingInfo {
            ok: true,
            api_version: body.version,
            server_version: body.server_version,
            server_type: body.server_type,
            open_subsonic: body.open_subsonic,
            latency_ms,
        })
    }

    pub async fn get_artists(&self) -> NaviResult<Vec<Artist>> {
        let body = self.request_json("getArtists", &[], 3).await?;
        let mut out = Vec::new();
        if let Some(container) = body.artists {
            for group in container.index {
                for artist in group.artist {
                    out.push(artist.into_model());
                }
            }
        }
        Ok(out)
    }

    pub async fn get_artist(&self, artist_id: &str) -> NaviResult<ArtistDetail> {
        let params = [("id", artist_id.to_string())];
        let body = self.request_json("getArtist", &params, 3).await?;
        let dto = body.artist.ok_or_else(|| NaviError::SubsonicApi {
            code: 70,
            message: "Artist not found".into(),
        })?;
        let albums: Vec<Album> = dto.album.iter().map(|a| a.to_album_model()).collect();
        let artist = dto.into_model();

        // Fetch optional biography via getArtistInfo2 without failing if unavailable
        let biography = match self.request_json("getArtistInfo2", &params, 1).await {
            Ok(info_body) => info_body.artist_info2.and_then(|i| i.biography),
            Err(_) => None,
        };

        Ok(ArtistDetail {
            artist,
            biography,
            albums,
        })
    }

    pub async fn get_album_list2(
        &self,
        list_type: AlbumListType,
        size: u32,
        offset: u32,
        genre: Option<&str>,
    ) -> NaviResult<Vec<Album>> {
        let type_str = match list_type {
            AlbumListType::Newest => "newest",
            AlbumListType::Recent => "recent",
            AlbumListType::Frequent => "frequent",
            AlbumListType::AlphabeticalByName => "alphabeticalByName",
            AlbumListType::AlphabeticalByArtist => "alphabeticalByArtist",
            AlbumListType::Starred => "starred",
            AlbumListType::Random => "random",
            AlbumListType::ByGenre => "byGenre",
        };
        let mut params = vec![
            ("type", type_str.to_string()),
            ("size", size.clamp(1, 500).to_string()),
            ("offset", offset.to_string()),
        ];
        if let Some(g) = genre {
            params.push(("genre", g.to_string()));
        }
        let body = self.request_json("getAlbumList2", &params, 3).await?;
        Ok(body
            .album_list2
            .map(|c| c.album.iter().map(|a| a.to_album_model()).collect())
            .unwrap_or_default())
    }

    pub async fn get_album(&self, album_id: &str) -> NaviResult<AlbumDetail> {
        let params = [("id", album_id.to_string())];
        let body = self.request_json("getAlbum", &params, 3).await?;
        let dto = body.album.ok_or_else(|| NaviError::SubsonicApi {
            code: 70,
            message: "Album not found".into(),
        })?;
        let album = dto.to_album_model();
        let songs = dto.song.into_iter().map(SongDto::into_model).collect();
        Ok(AlbumDetail { album, songs })
    }

    pub async fn get_song(&self, song_id: &str) -> NaviResult<Track> {
        let params = [("id", song_id.to_string())];
        let body = self.request_json("getSong", &params, 3).await?;
        let dto = body.song.ok_or_else(|| NaviError::SubsonicApi {
            code: 70,
            message: "Song not found".into(),
        })?;
        Ok(dto.into_model())
    }

    pub async fn get_playlists(&self) -> NaviResult<Vec<PlaylistSummary>> {
        let body = self.request_json("getPlaylists", &[], 3).await?;
        Ok(body
            .playlists
            .map(|p| p.playlist.iter().map(|pl| pl.to_summary()).collect())
            .unwrap_or_default())
    }

    pub async fn get_playlist(&self, playlist_id: &str) -> NaviResult<PlaylistDetail> {
        let params = [("id", playlist_id.to_string())];
        let body = self.request_json("getPlaylist", &params, 3).await?;
        let dto = body.playlist.ok_or_else(|| NaviError::SubsonicApi {
            code: 70,
            message: "Playlist not found".into(),
        })?;
        Ok(dto.into_detail())
    }

    pub async fn create_playlist(
        &self,
        name: &str,
        song_ids: &[String],
    ) -> NaviResult<Option<PlaylistDetail>> {
        let mut params = vec![("name", name.to_string())];
        for sid in song_ids {
            params.push(("songId", sid.clone()));
        }
        let body = self.request_json("createPlaylist", &params, 2).await?;
        Ok(body.playlist.map(|p| p.into_detail()))
    }

    pub async fn update_playlist(
        &self,
        playlist_id: &str,
        name: Option<&str>,
        comment: Option<&str>,
        song_ids_to_add: &[String],
        song_indexes_to_remove: &[u32],
    ) -> NaviResult<()> {
        let mut params = vec![("playlistId", playlist_id.to_string())];
        if let Some(n) = name {
            params.push(("name", n.to_string()));
        }
        if let Some(c) = comment {
            params.push(("comment", c.to_string()));
        }
        for sid in song_ids_to_add {
            params.push(("songIdToAdd", sid.clone()));
        }
        for idx in song_indexes_to_remove {
            params.push(("songIndexToRemove", idx.to_string()));
        }
        let _ = self.request_json("updatePlaylist", &params, 2).await?;
        Ok(())
    }

    pub async fn delete_playlist(&self, playlist_id: &str) -> NaviResult<()> {
        let params = [("id", playlist_id.to_string())];
        let _ = self.request_json("deletePlaylist", &params, 2).await?;
        Ok(())
    }

    pub async fn search3(
        &self,
        query: &str,
        artist_count: u32,
        album_count: u32,
        song_count: u32,
    ) -> NaviResult<SearchResults> {
        let params = [
            ("query", query.to_string()),
            ("artistCount", artist_count.to_string()),
            ("albumCount", album_count.to_string()),
            ("songCount", song_count.to_string()),
        ];
        let body = self.request_json("search3", &params, 3).await?;
        if let Some(sr) = body.search_result3 {
            Ok(SearchResults {
                artists: sr.artist.into_iter().map(|a| a.into_model()).collect(),
                albums: sr.album.iter().map(|a| a.to_album_model()).collect(),
                songs: sr.song.into_iter().map(SongDto::into_model).collect(),
            })
        } else {
            Ok(SearchResults {
                artists: vec![],
                albums: vec![],
                songs: vec![],
            })
        }
    }

    pub async fn get_starred2(&self) -> NaviResult<StarredItems> {
        let body = self.request_json("getStarred2", &[], 3).await?;
        if let Some(st) = body.starred2 {
            Ok(StarredItems {
                artists: st.artist.into_iter().map(|a| a.into_model()).collect(),
                albums: st.album.iter().map(|a| a.to_album_model()).collect(),
                songs: st.song.into_iter().map(SongDto::into_model).collect(),
            })
        } else {
            Ok(StarredItems {
                artists: vec![],
                albums: vec![],
                songs: vec![],
            })
        }
    }

    pub async fn set_starred(
        &self,
        song_id: Option<&str>,
        album_id: Option<&str>,
        artist_id: Option<&str>,
        starred: bool,
    ) -> NaviResult<()> {
        let mut params = Vec::new();
        if let Some(id) = song_id {
            params.push(("id", id.to_string()));
        }
        if let Some(id) = album_id {
            params.push(("albumId", id.to_string()));
        }
        if let Some(id) = artist_id {
            params.push(("artistId", id.to_string()));
        }
        let endpoint = if starred { "star" } else { "unstar" };
        let _ = self.request_json(endpoint, &params, 2).await?;
        Ok(())
    }

    pub async fn get_random_songs(&self, size: u32, genre: Option<&str>) -> NaviResult<Vec<Track>> {
        let mut params = vec![("size", size.clamp(1, 500).to_string())];
        if let Some(g) = genre {
            params.push(("genre", g.to_string()));
        }
        let body = self.request_json("getRandomSongs", &params, 3).await?;
        Ok(body
            .random_songs
            .map(|rs| rs.song.into_iter().map(SongDto::into_model).collect())
            .unwrap_or_default())
    }

    pub async fn get_genres(&self) -> NaviResult<Vec<GenreItem>> {
        let body = self.request_json("getGenres", &[], 3).await?;
        Ok(body
            .genres
            .map(|g| g.genre.into_iter().map(|item| item.into_model()).collect())
            .unwrap_or_default())
    }

    pub async fn scrobble(
        &self,
        song_id: &str,
        submission: bool,
        timestamp_ms: Option<i64>,
    ) -> NaviResult<()> {
        let mut params = vec![
            ("id", song_id.to_string()),
            ("submission", submission.to_string()),
        ];
        if let Some(ts) = timestamp_ms {
            params.push(("time", ts.to_string()));
        }
        let _ = self.request_json("scrobble", &params, 2).await?;
        Ok(())
    }

    /// Fetches OpenSubsonic `getLyricsBySongId` first (supports synced LRC timestamps),
    /// falling back gracefully to classic Subsonic `getLyrics` by artist & title.
    pub async fn get_lyrics(
        &self,
        song_id: &str,
        artist: &str,
        title: &str,
    ) -> NaviResult<Option<TrackLyrics>> {
        let id_params = [("id", song_id.to_string())];
        if let Ok(body) = self.request_json("getLyricsBySongId", &id_params, 1).await {
            if let Some(list) = body.lyrics_list {
                if let Some(best) = list
                    .structured_lyrics
                    .into_iter()
                    .max_by_key(|l| l.synced as u8)
                {
                    let model = best.into_model();
                    if !model.lines.is_empty() {
                        return Ok(Some(model));
                    }
                }
            }
        }

        let classic_params = [
            ("artist", artist.to_string()),
            ("title", title.to_string()),
        ];
        if let Ok(body) = self.request_json("getLyrics", &classic_params, 1).await {
            if let Some(classic) = body.lyrics {
                if let Some(raw) = classic.value {
                    let trimmed = raw.trim();
                    if !trimmed.is_empty() {
                        return Ok(Some(parse_plain_or_lrc_lyrics(trimmed)));
                    }
                }
            }
        }

        Ok(None)
    }

    /// Builds a signed `getCoverArt` URL with explicit pixel `size` so Navidrome downscales server-side.
    pub fn cover_art_url(&self, cover_id: &str, size_px: u32) -> NaviResult<String> {
        let params = [
            ("id", cover_id.to_string()),
            ("size", size_px.clamp(64, 1200).to_string()),
        ];
        Ok(self.build_endpoint_url("getCoverArt", &params)?.to_string())
    }

    pub async fn fetch_cover_art_bytes(&self, cover_id: &str, size_px: u32) -> NaviResult<Vec<u8>> {
        let url = self.cover_art_url(cover_id, size_px)?;
        let resp = self
            .api_http
            .get(&url)
            .send()
            .await
            .map_err(NaviError::from_reqwest)?;
        if !resp.status().is_success() {
            return Err(NaviError::Network(format!(
                "Cover art HTTP {}",
                resp.status()
            )));
        }
        let bytes = resp.bytes().await.map_err(NaviError::from_reqwest)?;
        Ok(bytes.to_vec())
    }

    /// Builds a signed `stream` URL honoring `maxBitRate` and `format`.
    pub fn stream_url(&self, song_id: &str, quality: AudioQualityPreset) -> NaviResult<String> {
        let mut params = vec![("id", song_id.to_string())];
        if let Some(mbr) = quality.max_bit_rate_kbps() {
            params.push(("maxBitRate", mbr.to_string()));
        }
        if let Some(fmt) = quality.format_param() {
            params.push(("format", fmt.to_string()));
        }
        params.push(("estimateContentLength", "true".to_string()));
        Ok(self.build_endpoint_url("stream", &params)?.to_string())
    }

    /// Builds a signed `download` URL to retrieve the original untouched file from Navidrome.
    pub fn download_url(&self, song_id: &str) -> NaviResult<String> {
        let params = [("id", song_id.to_string())];
        Ok(self.build_endpoint_url("download", &params)?.to_string())
    }
}

/// Parses inline LRC `[mm:ss.xx]` timestamps if present in classic `getLyrics` payloads.
pub fn parse_plain_or_lrc_lyrics(raw: &str) -> TrackLyrics {
    let mut lines = Vec::new();
    let mut any_synced = false;

    for raw_line in raw.lines() {
        let line = raw_line.trim();
        if let Some(rest) = line.strip_prefix('[') {
            if let Some((tag, text)) = rest.split_once(']') {
                if let Some(ms) = parse_lrc_timestamp_ms(tag) {
                    any_synced = true;
                    lines.push(LyricLine {
                        start_ms: Some(ms),
                        text: text.trim().to_string(),
                    });
                    continue;
                }
            }
        }
        lines.push(LyricLine {
            start_ms: None,
            text: line.to_string(),
        });
    }

    let plain_text = lines
        .iter()
        .map(|l| l.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    TrackLyrics {
        synced: any_synced,
        lines,
        plain_text,
    }
}

fn parse_lrc_timestamp_ms(tag: &str) -> Option<i64> {
    let (mins_s, secs_s) = tag.split_once(':')?;
    let mins: i64 = mins_s.trim().parse().ok()?;
    let secs: f64 = secs_s.trim().parse().ok()?;
    Some((mins * 60_000) + (secs * 1000.0).round() as i64)
}
