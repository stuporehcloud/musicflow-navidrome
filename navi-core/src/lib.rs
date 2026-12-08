pub mod bridge;
pub mod cache;
pub mod db;
pub mod downloads;
pub mod dsp;
pub mod error;
pub mod ffi;
pub mod i18n;
pub mod models;
pub mod prefetch;
pub mod subsonic;
pub mod wishlist;

pub use error::{NaviError, NaviResult};
pub use ffi::{global_eq_handle, NaviCoreRuntime};
pub use models::*;

uniffi::setup_scaffolding!();

#[cfg(test)]
mod integration_tests {
    use super::*;
    use std::io::Read;
    use tempfile::tempdir;
    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn sample_track(id: &str, title: &str) -> Track {
        Track {
            id: id.into(),
            title: title.into(),
            artist: "Sfera Ebbasta".into(),
            artist_id: Some("art-1".into()),
            album: "Rockstar".into(),
            album_id: Some("alb-1".into()),
            cover_art: None,
            duration_secs: 185,
            bit_rate: Some(1411),
            bit_depth: Some(24),
            sampling_rate: Some(96_000),
            suffix: Some("flac".into()),
            content_type: Some("audio/flac".into()),
            size_bytes: Some(4096),
            track_number: Some(1),
            disc_number: Some(1),
            year: Some(2025),
            genre: Some("Trap".into()),
            starred: false,
            created: None,
        }
    }

    #[tokio::test]
    async fn test_subsonic_ping_and_auth_error_handling() {
        let server = MockServer::start().await;

        Mock::given(method("GET"))
            .and(path("/rest/ping.view"))
            .and(query_param("u", "demo_user"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "subsonic-response": {
                    "status": "ok",
                    "version": "1.16.1",
                    "type": "navidrome",
                    "serverVersion": "0.53.3",
                    "openSubsonic": true
                }
            })))
            .mount(&server)
            .await;

        let cfg = ServerConfig {
            base_url: server.uri(),
            username: "demo_user".into(),
            accept_invalid_certs: false,
        };
        let cli = crate::subsonic::SubsonicClient::new(&cfg, "correct_pass").unwrap();
        let info = cli.ping().await.unwrap();
        assert!(info.ok);
        assert!(info.open_subsonic);
        assert_eq!(info.server_version.as_deref(), Some("0.53.3"));

        // Verify Subsonic code 40 maps to AuthFailed
        let bad_server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/rest/ping.view"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "subsonic-response": {
                    "status": "failed",
                    "version": "1.16.1",
                    "error": { "code": 40, "message": "Wrong username or password" }
                }
            })))
            .mount(&bad_server)
            .await;

        let bad_cfg = ServerConfig {
            base_url: bad_server.uri(),
            username: "wrong".into(),
            accept_invalid_certs: false,
        };
        let bad_cli = crate::subsonic::SubsonicClient::new(&bad_cfg, "bad").unwrap();
        let err = bad_cli.ping().await.unwrap_err();
        assert!(matches!(err, NaviError::AuthFailed(_)));
    }

    #[test]
    fn test_download_queue_pause_resume_cancel_and_complete() {
        let server_rt = tokio::runtime::Runtime::new().unwrap();
        let mock_uri = server_rt.block_on(async {
            let server = MockServer::start().await;
            Mock::given(method("GET"))
                .and(path("/rest/ping.view"))
                .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "subsonic-response": { "status": "ok", "version": "1.16.1", "openSubsonic": true }
                })))
                .mount(&server)
                .await;

            Mock::given(method("GET"))
                .and(path("/rest/download.view"))
                .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![0xABu8; 8192]))
                .mount(&server)
                .await;

            // Keep server alive on background task during sync test
            let uri = server.uri();
            std::mem::forget(server);
            uri
        });

        let dir = tempdir().unwrap();
        let core = NaviCoreRuntime::new(dir.path().to_string_lossy().to_string()).unwrap();
        core.connect_and_save(
            ServerConfig {
                base_url: mock_uri,
                username: "user".into(),
                accept_invalid_certs: false,
            },
            "pass".into(),
        )
        .unwrap();

        // Offline pause check: go offline first, enqueue 2 tracks, cancel track 2, then go online -> track 1 completes!
        core.set_connectivity(false, false);
        let t1 = sample_track("dl-a", "Soldi Puliti");
        let t2 = sample_track("dl-b", "BON TON");
        core.enqueue_download_tracks(vec![t1.clone(), t2.clone()], Some("Test Album".into()))
            .unwrap();

        core.pause_download("dl-b".into()).unwrap();
        assert_eq!(core.list_downloads().unwrap().len(), 2);

        // Bring network back -> dl-a downloads automatically while dl-b stays Paused!
        core.set_connectivity(true, true);
        for _ in 0..40 {
            let list = core.list_downloads().unwrap();
            let a_done = list
                .iter()
                .any(|d| d.track_id == "dl-a" && d.status == DownloadStatus::Completed);
            if a_done {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }

        let items = core.list_downloads().unwrap();
        let item_a = items.iter().find(|d| d.track_id == "dl-a").unwrap();
        let item_b = items.iter().find(|d| d.track_id == "dl-b").unwrap();
        assert_eq!(item_a.status, DownloadStatus::Completed);
        assert_eq!(item_a.bytes_downloaded, 8192);
        assert_eq!(item_b.status, DownloadStatus::Paused);

        // Cancel dl-b -> removed cleanly
        core.cancel_download("dl-b".into()).unwrap();
        assert_eq!(core.list_downloads().unwrap().len(), 1);
    }

    #[test]
    fn test_connection_drop_after_track_start_plays_current_and_next_3_prefetched_tracks() {
        let server_rt = tokio::runtime::Runtime::new().unwrap();
        let mock_uri = server_rt.block_on(async {
            let server = MockServer::start().await;
            Mock::given(method("GET"))
                .and(path("/rest/ping.view"))
                .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "subsonic-response": { "status": "ok", "version": "1.16.1", "openSubsonic": true }
                })))
                .mount(&server)
                .await;

            for (id, byte) in [("s0", 0x10u8), ("s1", 0x11), ("s2", 0x12), ("s3", 0x13), ("s4", 0x14)] {
                Mock::given(method("GET"))
                    .and(path("/rest/stream.view"))
                    .and(query_param("id", id))
                    .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![byte; 4096]))
                    .mount(&server)
                    .await;
            }
            let uri = server.uri();
            std::mem::forget(server);
            uri
        });

        let dir = tempdir().unwrap();
        let core = NaviCoreRuntime::new(dir.path().to_string_lossy().to_string()).unwrap();
        core.connect_and_save(
            ServerConfig {
                base_url: mock_uri,
                username: "user".into(),
                accept_invalid_certs: false,
            },
            "pass".into(),
        )
        .unwrap();

        let queue: Vec<Track> = (0..5)
            .map(|i| sample_track(&format!("s{i}"), &format!("Song {i}")))
            .collect();

        // Start progressive stream of s0 AND notify queue at index 0 -> prefetches s1, s2, s3!
        let prog_s0 = core.transfer_engine().open_progressive_stream(&queue[0]).unwrap();
        core.notify_queue_state(queue.clone(), Some(0), RepeatMode::Off);

        // Wait briefly for progressive buffer of s0 + prefetch of s1, s2, s3 to land on disk
        for _ in 0..50 {
            if core.is_track_available_offline("s0".into())
                && core.is_track_available_offline("s1".into())
                && core.is_track_available_offline("s2".into())
                && core.is_track_available_offline("s3".into())
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }

        // Simulate abrupt total network disconnection!
        core.set_connectivity(false, false);

        // 1. Current track s0 finishes reading all 4096 bytes cleanly from its progressive stream reader!
        let mut reader = prog_s0.open_reader().unwrap();
        let mut s0_bytes = Vec::new();
        reader.read_to_end(&mut s0_bytes).unwrap();
        assert_eq!(s0_bytes.len(), 4096);
        assert!(s0_bytes.iter().all(|&b| b == 0x10));

        // 2. Next 3 tracks (s1, s2, s3) resolve directly from local DiskCache while offline without errors!
        for (idx, expected_byte) in [(1usize, 0x11u8), (2, 0x12), (3, 0x13)] {
            let src = core.resolve_playback_source(queue[idx].clone()).unwrap();
            match src {
                PlaybackSourceKind::DiskCache { path } => {
                    let data = std::fs::read(path).unwrap();
                    assert_eq!(data.len(), 4096);
                    assert!(data.iter().all(|&b| b == expected_byte));
                }
                other => panic!("Expected DiskCache for s{idx}, got {other:?}"),
            }
        }

        // Track s4 (outside the 3-track prefetch window) was NOT prefetched and returns OfflineBlocked cleanly
        let s4_res = core.resolve_playback_source(queue[4].clone());
        assert!(matches!(s4_res, Err(NaviError::OfflineBlocked(_))));
    }

    #[test]
    fn test_login_and_dashboard_inside_tokio_spawn_blocking_and_messy_navidrome_json() {
        let server_rt = tokio::runtime::Runtime::new().unwrap();
        let mock_uri = server_rt.block_on(async {
            let server = MockServer::start().await;
            Mock::given(method("GET"))
                .and(path("/rest/ping.view"))
                .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "subsonic-response": {
                        "status": "ok",
                        "version": "1.16.1",
                        "type": "navidrome",
                        "serverVersion": "0.53.3",
                        "openSubsonic": true
                    }
                })))
                .mount(&server)
                .await;

            // Real-world messy Navidrome payload: negative year (-1), integer/float fields, missing optional fields
            Mock::given(method("GET"))
                .and(path("/rest/getAlbumList2.view"))
                .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "subsonic-response": {
                        "status": "ok",
                        "version": "1.16.1",
                        "albumList2": {
                            "album": [{
                                "id": 12345,
                                "name": "Messy Tags Album",
                                "artist": "Test Artist",
                                "songCount": 10,
                                "duration": 2150,
                                "year": -1
                            }]
                        }
                    }
                })))
                .mount(&server)
                .await;

            let uri = server.uri();
            std::mem::forget(server);
            uri
        });

        let dir = tempdir().unwrap();
        let core = NaviCoreRuntime::new(dir.path().to_string_lossy().to_string()).unwrap();

        // Reproduce the exact `tokio_handle().spawn(async { tokio::task::spawn_blocking(...) })` call chain
        let (tx, rx) = std::sync::mpsc::channel();
        let core_c = core.clone();
        core.tokio_handle().spawn(async move {
            let res = tokio::task::spawn_blocking(move || {
                let info = core_c.connect_and_save(
                    ServerConfig {
                        base_url: mock_uri,
                        username: "user".into(),
                        accept_invalid_certs: false,
                    },
                    "pass".into(),
                )?;
                let albums = core_c.get_album_list(AlbumListType::Recent, 10, 0, None)?;
                Ok::<_, NaviError>((info, albums))
            })
            .await;
            let _ = tx.send(res);
        });

        let join_res = rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("login task completed");
        let (info, albums) = join_res
            .expect("spawn_blocking must NOT panic with runtime re-entry")
            .expect("connect_and_save + get_album_list succeeded");
        assert!(info.ok);
        assert_eq!(albums.len(), 1);
        assert_eq!(albums[0].id, "12345");
        assert_eq!(albums[0].year, None);
    }
}
