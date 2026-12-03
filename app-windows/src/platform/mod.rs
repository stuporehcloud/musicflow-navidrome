use std::path::PathBuf;
use tokio::sync::mpsc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemMediaEvent {
    Play,
    Pause,
    Next,
    Previous,
    Stop,
}

/// Returns `%APPDATA%\MusicFlow`, creating the directory if needed.
pub fn resolve_appdata_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("MusicFlow");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

const CRED_TARGET_NAME: &str = "MusicFlow_Navidrome_ServerPassword";

/// Stores and retrieves the Navidrome password securely inside Windows Credential Manager (`WinCred`).
#[cfg(windows)]
pub mod credentials {
    use super::CRED_TARGET_NAME;
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_FLAGS,
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
    };

    fn to_utf16_null(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn save_password(username: &str, password: &str) -> Result<(), String> {
        let mut target_w = to_utf16_null(CRED_TARGET_NAME);
        let mut user_w = to_utf16_null(username);
        let pass_utf16: Vec<u16> = password.encode_utf16().collect();
        let blob_bytes_len = (pass_utf16.len() * 2) as u32;

        let cred = CREDENTIALW {
            Flags: CRED_FLAGS(0),
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(target_w.as_mut_ptr()),
            Comment: PWSTR::null(),
            LastWritten: Default::default(),
            CredentialBlobSize: blob_bytes_len,
            CredentialBlob: if blob_bytes_len == 0 {
                std::ptr::null_mut()
            } else {
                pass_utf16.as_ptr() as *mut u8
            },
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            AttributeCount: 0,
            Attributes: std::ptr::null_mut(),
            TargetAlias: PWSTR::null(),
            UserName: PWSTR(user_w.as_mut_ptr()),
        };

        unsafe {
            CredWriteW(&cred, 0).map_err(|e| format!("CredWriteW failed: {e}"))?;
        }
        Ok(())
    }

    pub fn load_password() -> Option<String> {
        let target_w = to_utf16_null(CRED_TARGET_NAME);
        let mut pcred: *mut CREDENTIALW = std::ptr::null_mut();
        unsafe {
            if CredReadW(
                PCWSTR(target_w.as_ptr()),
                CRED_TYPE_GENERIC,
                0,
                &mut pcred,
            )
            .is_err()
                || pcred.is_null()
            {
                return None;
            }
            let cred = &*pcred;
            let result = if cred.CredentialBlob.is_null() || cred.CredentialBlobSize == 0 {
                Some(String::new())
            } else {
                let u16_len = (cred.CredentialBlobSize as usize) / 2;
                let slice =
                    std::slice::from_raw_parts(cred.CredentialBlob as *const u16, u16_len);
                Some(String::from_utf16_lossy(slice))
            };
            CredFree(pcred as *const _);
            result
        }
    }

    pub fn delete_password() {
        let target_w = to_utf16_null(CRED_TARGET_NAME);
        unsafe {
            let _ = CredDeleteW(PCWSTR(target_w.as_ptr()), CRED_TYPE_GENERIC, 0);
        }
    }
}

#[cfg(not(windows))]
pub mod credentials {
    pub fn save_password(_username: &str, _password: &str) -> Result<(), String> {
        Ok(())
    }
    pub fn load_password() -> Option<String> {
        None
    }
    pub fn delete_password() {}
}

/// Windows 10/11 System Media Transport Controls (SMTC) integration for unpackaged portable `.exe`.
/// Handles OS media flyout metadata, playback state, and hardware/Bluetooth media keys event-driven.
#[cfg(windows)]
pub struct SmtcBridge {
    _player: windows::Media::Playback::MediaPlayer,
    smtc: windows::Media::SystemMediaTransportControls,
}

#[cfg(windows)]
impl SmtcBridge {
    pub fn new(event_tx: mpsc::UnboundedSender<SystemMediaEvent>) -> Option<Self> {
        use windows::Foundation::TypedEventHandler;
        use windows::Media::Playback::MediaPlayer;
        use windows::Media::{
            MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls,
            SystemMediaTransportControlsButton, SystemMediaTransportControlsButtonPressedEventArgs,
        };

        let player = MediaPlayer::new().ok()?;
        if let Ok(cmd_mgr) = player.CommandManager() {
            let _ = cmd_mgr.SetIsEnabled(false);
        }
        let smtc = player.SystemMediaTransportControls().ok()?;
        let _ = smtc.SetIsEnabled(true);
        let _ = smtc.SetIsPlayEnabled(true);
        let _ = smtc.SetIsPauseEnabled(true);
        let _ = smtc.SetIsNextEnabled(true);
        let _ = smtc.SetIsPreviousEnabled(true);
        let _ = smtc.SetIsStopEnabled(true);
        let _ = smtc.SetPlaybackStatus(MediaPlaybackStatus::Closed);

        if let Ok(updater) = smtc.DisplayUpdater() {
            let _ = updater.SetType(MediaPlaybackType::Music);
            let _ = updater.Update();
        }

        let handler = TypedEventHandler::<
            SystemMediaTransportControls,
            SystemMediaTransportControlsButtonPressedEventArgs,
        >::new(move |_, args| {
            if let Some(args) = args {
                if let Ok(btn) = args.Button() {
                    let mapped = match btn {
                        SystemMediaTransportControlsButton::Play => Some(SystemMediaEvent::Play),
                        SystemMediaTransportControlsButton::Pause => Some(SystemMediaEvent::Pause),
                        SystemMediaTransportControlsButton::Next => Some(SystemMediaEvent::Next),
                        SystemMediaTransportControlsButton::Previous => {
                            Some(SystemMediaEvent::Previous)
                        }
                        SystemMediaTransportControlsButton::Stop => Some(SystemMediaEvent::Stop),
                        _ => None,
                    };
                    if let Some(ev) = mapped {
                        let _ = event_tx.send(ev);
                    }
                }
            }
            Ok(())
        });
        let _ = smtc.ButtonPressed(&handler);

        Some(Self {
            _player: player,
            smtc,
        })
    }

    pub fn update_metadata(&self, title: &str, artist: &str, album: &str) {
        use windows::core::HSTRING;
        use windows::Media::MediaPlaybackType;

        if let Ok(updater) = self.smtc.DisplayUpdater() {
            let _ = updater.SetType(MediaPlaybackType::Music);
            if let Ok(music) = updater.MusicProperties() {
                let _ = music.SetTitle(&HSTRING::from(title));
                let _ = music.SetArtist(&HSTRING::from(artist));
                let _ = music.SetAlbumTitle(&HSTRING::from(album));
            }
            let _ = updater.Update();
        }
    }

    pub fn update_playback_state(&self, is_playing: bool, has_track: bool) {
        use windows::Media::MediaPlaybackStatus;
        let status = if !has_track {
            MediaPlaybackStatus::Closed
        } else if is_playing {
            MediaPlaybackStatus::Playing
        } else {
            MediaPlaybackStatus::Paused
        };
        let _ = self.smtc.SetPlaybackStatus(status);
    }
}
