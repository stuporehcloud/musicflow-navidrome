use crate::error::{NaviError, NaviResult};
use crate::models::{BridgeDownloadJob, BridgeJobStatus, OnlineTrack};
use crate::subsonic::SubsonicClient;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Debug, Deserialize)]
struct BridgeSearchResponse {
    #[serde(default)]
    results: Vec<BridgeSearchItemDto>,
}

#[derive(Debug, Deserialize)]
struct BridgeSearchItemDto {
    id: String,
    title: String,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    album: String,
    #[serde(default)]
    duration_secs: u32,
    #[serde(default)]
    cover_url: String,
    #[serde(default)]
    source_url: String,
    #[serde(default)]
    already_in_library: bool,
    #[serde(default)]
    matched_track_id: Option<String>,
    #[serde(default)]
    job_id: Option<String>,
    #[serde(default)]
    job_status: Option<String>,
}

#[derive(Debug, Serialize)]
struct BridgeEnqueueRequest<'a> {
    id: &'a str,
    source_url: &'a str,
    title: &'a str,
    artist: &'a str,
    album: &'a str,
    cover_url: &'a str,
}

#[derive(Debug, Deserialize)]
struct BridgeJobDto {
    job_id: String,
    #[serde(default)]
    track_id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    album: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    message: String,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    matched_track_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct BridgeErrorDetail {
    detail: Option<String>,
}

fn parse_job_status(raw: Option<&str>) -> BridgeJobStatus {
    match raw.unwrap_or("").trim().to_ascii_lowercase().as_str() {
        "queued" => BridgeJobStatus::Queued,
        "downloading" => BridgeJobStatus::Downloading,
        "scanning" => BridgeJobStatus::Scanning,
        "completed" => BridgeJobStatus::Completed,
        "error" => BridgeJobStatus::Error,
        _ => BridgeJobStatus::Idle,
    }
}

impl From<BridgeSearchItemDto> for OnlineTrack {
    fn from(d: BridgeSearchItemDto) -> Self {
        let status = if d.already_in_library {
            BridgeJobStatus::Completed
        } else {
            parse_job_status(d.job_status.as_deref())
        };
        Self {
            id: d.id,
            title: d.title,
            artist: d.artist,
            album: d.album,
            duration_secs: d.duration_secs,
            cover_url: d.cover_url,
            source_url: d.source_url,
            already_in_library: d.already_in_library,
            matched_track_id: d.matched_track_id,
            job_id: d.job_id,
            job_status: status,
        }
    }
}

impl From<BridgeJobDto> for BridgeDownloadJob {
    fn from(d: BridgeJobDto) -> Self {
        Self {
            job_id: d.job_id,
            track_id: d.track_id,
            title: d.title,
            artist: d.artist,
            album: d.album,
            status: parse_job_status(Some(&d.status)),
            message: d.message,
            error: d.error,
            matched_track_id: d.matched_track_id,
        }
    }
}

/// Client for the MusicFlow Bridge REST API (`/bridge-api/...`), derived directly from the
/// active `SubsonicClient` server URL, TLS settings, and salted MD5 credentials.
pub struct BridgeClient<'a> {
    subsonic: &'a SubsonicClient,
}

impl<'a> BridgeClient<'a> {
    pub fn from_subsonic(subsonic: &'a SubsonicClient) -> Self {
        Self { subsonic }
    }

    fn endpoint_url(&self, sub_path: &str) -> NaviResult<Url> {
        let clean = sub_path.trim_start_matches('/');
        let joined = self
            .subsonic
            .base_url()
            .join(&format!("bridge-api/{clean}"))?;
        Ok(joined)
    }

    fn auth_headers(&self) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (k, v) in self.subsonic.auth_query_pairs() {
            let header_name = match k.as_str() {
                "u" => Some("x-subsonic-u"),
                "t" => Some("x-subsonic-t"),
                "s" => Some("x-subsonic-s"),
                "v" => Some("x-subsonic-v"),
                "c" => Some("x-subsonic-c"),
                _ => None,
            };
            if let Some(name) = header_name {
                if let (Ok(hn), Ok(hv)) = (
                    HeaderName::from_bytes(name.as_bytes()),
                    HeaderValue::from_str(&v),
                ) {
                    headers.insert(hn, hv);
                }
            }
        }
        headers
    }

    async fn parse_error_response(resp: reqwest::Response) -> NaviError {
        let status = resp.status();
        let body_text = resp.text().await.unwrap_or_default();
        let detail = serde_json::from_str::<BridgeErrorDetail>(&body_text)
            .ok()
            .and_then(|d| d.detail)
            .filter(|s| !s.trim().is_empty());

        if status.as_u16() == 401 || status.as_u16() == 403 {
            return NaviError::AuthFailed(
                detail.unwrap_or_else(|| format!("Bridge auth failed ({status})")),
            );
        }
        NaviError::Network(detail.unwrap_or_else(|| format!("Bridge HTTP {status}")))
    }

    pub async fn search(&self, query: &str, limit: u32) -> NaviResult<Vec<OnlineTrack>> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        let mut url = self.endpoint_url("search")?;
        {
            let mut qp = url.query_pairs_mut();
            qp.append_pair("q", trimmed);
            qp.append_pair("limit", &limit.clamp(1, 20).to_string());
        }
        let resp = self
            .subsonic
            .api_http_client()
            .get(url)
            .headers(self.auth_headers())
            .send()
            .await
            .map_err(NaviError::from_reqwest)?;

        if !resp.status().is_success() {
            return Err(Self::parse_error_response(resp).await);
        }

        let payload: BridgeSearchResponse = resp.json().await.map_err(NaviError::from_reqwest)?;
        Ok(payload.results.into_iter().map(OnlineTrack::from).collect())
    }

    pub async fn enqueue_download(&self, track: &OnlineTrack) -> NaviResult<BridgeDownloadJob> {
        let url = self.endpoint_url("downloads")?;
        let body = BridgeEnqueueRequest {
            id: &track.id,
            source_url: &track.source_url,
            title: &track.title,
            artist: &track.artist,
            album: &track.album,
            cover_url: &track.cover_url,
        };
        let resp = self
            .subsonic
            .api_http_client()
            .post(url)
            .headers(self.auth_headers())
            .json(&body)
            .send()
            .await
            .map_err(NaviError::from_reqwest)?;

        if !resp.status().is_success() {
            return Err(Self::parse_error_response(resp).await);
        }

        let dto: BridgeJobDto = resp.json().await.map_err(NaviError::from_reqwest)?;
        Ok(BridgeDownloadJob::from(dto))
    }

    pub async fn get_job_status(&self, job_id: &str) -> NaviResult<BridgeDownloadJob> {
        let clean_id = job_id.trim();
        if clean_id.is_empty() {
            return Err(NaviError::InvalidUrl("Empty job_id".into()));
        }
        let url = self.endpoint_url(&format!("downloads/{clean_id}"))?;
        let resp = self
            .subsonic
            .api_http_client()
            .get(url)
            .headers(self.auth_headers())
            .send()
            .await
            .map_err(NaviError::from_reqwest)?;

        if !resp.status().is_success() {
            return Err(Self::parse_error_response(resp).await);
        }

        let dto: BridgeJobDto = resp.json().await.map_err(NaviError::from_reqwest)?;
        Ok(BridgeDownloadJob::from(dto))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ServerConfig;
    use wiremock::matchers::{header_exists, method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn test_bridge_search_and_download_flow() {
        let server = MockServer::start().await;

        Mock::given(method("GET"))
            .and(path("/bridge-api/search"))
            .and(query_param("q", "Fenomeno Fabri Fibra"))
            .and(header_exists("x-subsonic-u"))
            .and(header_exists("x-subsonic-t"))
            .and(header_exists("x-subsonic-s"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "query": "Fenomeno Fabri Fibra",
                "results": [{
                    "id": "JqR1v4rQ8Rg",
                    "title": "Fenomeno",
                    "artist": "Fabri Fibra",
                    "album": "Fenomeno",
                    "duration_secs": 200,
                    "cover_url": "https://example.com/cover.jpg",
                    "source_url": "https://music.youtube.com/watch?v=JqR1v4rQ8Rg",
                    "already_in_library": false,
                    "matched_track_id": null,
                    "job_id": null,
                    "job_status": null
                }]
            })))
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/bridge-api/downloads"))
            .and(header_exists("x-subsonic-t"))
            .respond_with(ResponseTemplate::new(202).set_body_json(serde_json::json!({
                "job_id": "job123",
                "track_id": "JqR1v4rQ8Rg",
                "title": "Fenomeno",
                "artist": "Fabri Fibra",
                "album": "Fenomeno",
                "status": "queued",
                "message": "In coda...",
                "error": null,
                "matched_track_id": null
            })))
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path("/bridge-api/downloads/job123"))
            .and(header_exists("x-subsonic-t"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "job_id": "job123",
                "track_id": "JqR1v4rQ8Rg",
                "title": "Fenomeno",
                "artist": "Fabri Fibra",
                "album": "Fenomeno",
                "status": "completed",
                "message": "Pronto",
                "error": null,
                "matched_track_id": "nd-track-99"
            })))
            .mount(&server)
            .await;

        let cfg = ServerConfig {
            base_url: server.uri(),
            username: "demo".into(),
            accept_invalid_certs: false,
        };
        let sub = SubsonicClient::new(&cfg, "secret").unwrap();
        let bridge = BridgeClient::from_subsonic(&sub);

        let items = bridge.search("Fenomeno Fabri Fibra", 10).await.unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Fenomeno");
        assert_eq!(items[0].job_status, BridgeJobStatus::Idle);

        let enq = bridge.enqueue_download(&items[0]).await.unwrap();
        assert_eq!(enq.job_id, "job123");
        assert_eq!(enq.status, BridgeJobStatus::Queued);

        let st = bridge.get_job_status("job123").await.unwrap();
        assert_eq!(st.status, BridgeJobStatus::Completed);
        assert_eq!(st.matched_track_id.as_deref(), Some("nd-track-99"));
    }
}
