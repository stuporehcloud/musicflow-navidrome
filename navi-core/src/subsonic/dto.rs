use crate::models::{
    Album, Artist, GenreItem, LyricLine, PlaylistDetail, PlaylistSummary, Track, TrackLyrics,
};
use serde::{Deserialize, Deserializer};

fn de_string_or_num<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum StrOrNum {
        Str(String),
        Int(i64),
        Uint(u64),
        Float(f64),
    }
    match Option::<StrOrNum>::deserialize(d)? {
        Some(StrOrNum::Str(s)) => Ok(s),
        Some(StrOrNum::Int(v)) => Ok(v.to_string()),
        Some(StrOrNum::Uint(v)) => Ok(v.to_string()),
        Some(StrOrNum::Float(v)) => Ok(v.to_string()),
        None => Ok(String::new()),
    }
}

fn de_opt_string_or_num<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let s = de_string_or_num(d)?;
    if s.is_empty() {
        Ok(None)
    } else {
        Ok(Some(s))
    }
}

fn de_u32_lenient<'de, D: Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum NumVal {
        Int(i64),
        Float(f64),
        Str(String),
    }
    match Option::<NumVal>::deserialize(d)? {
        Some(NumVal::Int(v)) => Ok(v.max(0) as u32),
        Some(NumVal::Float(v)) => Ok(v.max(0.0).round() as u32),
        Some(NumVal::Str(s)) => Ok(s.parse::<i64>().unwrap_or(0).max(0) as u32),
        None => Ok(0),
    }
}

fn de_opt_u32_positive<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum NumVal {
        Int(i64),
        Float(f64),
        Str(String),
    }
    let val = match Option::<NumVal>::deserialize(d)? {
        Some(NumVal::Int(v)) => v,
        Some(NumVal::Float(v)) => v.round() as i64,
        Some(NumVal::Str(s)) => s.parse::<i64>().unwrap_or(-1),
        None => -1,
    };
    if val > 0 {
        Ok(Some(val as u32))
    } else {
        Ok(None)
    }
}

#[derive(Debug, Deserialize)]
pub struct SubsonicEnvelope {
    #[serde(rename = "subsonic-response")]
    pub response: SubsonicBody,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubsonicBody {
    pub status: String,
    #[serde(default)]
    pub version: String,
    #[serde(rename = "type")]
    pub server_type: Option<String>,
    pub server_version: Option<String>,
    #[serde(default)]
    pub open_subsonic: bool,
    pub error: Option<SubsonicApiErrorDto>,

    pub artists: Option<ArtistsIndexContainer>,
    pub artist: Option<ArtistDto>,
    pub artist_info2: Option<ArtistInfo2Dto>,
    pub album_list2: Option<AlbumListContainer>,
    pub album: Option<AlbumDto>,
    pub song: Option<SongDto>,
    pub random_songs: Option<SongListContainer>,
    pub playlists: Option<PlaylistsContainer>,
    pub playlist: Option<PlaylistDto>,
    pub search_result3: Option<SearchResult3Dto>,
    pub starred2: Option<Starred2Dto>,
    pub genres: Option<GenresContainer>,
    pub lyrics_list: Option<LyricsListDto>,
    pub lyrics: Option<ClassicLyricsDto>,
}

#[derive(Debug, Deserialize)]
pub struct SubsonicApiErrorDto {
    pub code: i32,
    #[serde(default)]
    pub message: String,
}

#[derive(Debug, Deserialize)]
pub struct ArtistsIndexContainer {
    #[serde(default)]
    pub index: Vec<ArtistIndexGroup>,
}

#[derive(Debug, Deserialize)]
pub struct ArtistIndexGroup {
    #[serde(default)]
    pub artist: Vec<ArtistDto>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistDto {
    #[serde(deserialize_with = "de_string_or_num")]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default, deserialize_with = "de_u32_lenient")]
    pub album_count: u32,
    #[serde(default, deserialize_with = "de_opt_string_or_num")]
    pub cover_art: Option<String>,
    pub artist_image_url: Option<String>,
    pub starred: Option<String>,
    #[serde(default)]
    pub album: Vec<AlbumDto>,
}

impl ArtistDto {
    pub fn into_model(self) -> Artist {
        Artist {
            id: self.id,
            name: self.name,
            album_count: self.album_count,
            cover_art: self.cover_art.or(self.artist_image_url),
            starred: self.starred.is_some(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistInfo2Dto {
    pub biography: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct AlbumListContainer {
    #[serde(default)]
    pub album: Vec<AlbumDto>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumDto {
    #[serde(deserialize_with = "de_string_or_num")]
    pub id: String,
    #[serde(alias = "title")]
    pub name: Option<String>,
    #[serde(default)]
    pub artist: String,
    #[serde(default, deserialize_with = "de_opt_string_or_num")]
    pub artist_id: Option<String>,
    #[serde(default, deserialize_with = "de_opt_string_or_num")]
    pub cover_art: Option<String>,
    #[serde(default, deserialize_with = "de_u32_lenient")]
    pub song_count: u32,
    #[serde(default, deserialize_with = "de_u32_lenient")]
    pub duration: u32,
    #[serde(default, deserialize_with = "de_opt_u32_positive")]
    pub year: Option<u32>,
    pub genre: Option<String>,
    pub starred: Option<String>,
    pub created: Option<String>,
    #[serde(default)]
    pub song: Vec<SongDto>,
}

impl AlbumDto {
    pub fn to_album_model(&self) -> Album {
        Album {
            id: self.id.clone(),
            name: self.name.clone().unwrap_or_else(|| "Unknown Album".into()),
            artist: if self.artist.is_empty() {
                "Unknown Artist".into()
            } else {
                self.artist.clone()
            },
            artist_id: self.artist_id.clone(),
            cover_art: self.cover_art.clone(),
            song_count: if self.song_count > 0 {
                self.song_count
            } else {
                self.song.len() as u32
            },
            duration_secs: self.duration,
            year: self.year,
            genre: self.genre.clone(),
            starred: self.starred.is_some(),
            created: self.created.clone(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct SongListContainer {
    #[serde(default)]
    pub song: Vec<SongDto>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SongDto {
    #[serde(deserialize_with = "de_string_or_num")]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default, deserialize_with = "de_opt_string_or_num")]
    pub artist_id: Option<String>,
    #[serde(default)]
    pub album: String,
    #[serde(default, deserialize_with = "de_opt_string_or_num")]
    pub album_id: Option<String>,
    #[serde(default, deserialize_with = "de_opt_string_or_num")]
    pub cover_art: Option<String>,
    #[serde(default, deserialize_with = "de_u32_lenient")]
    pub duration: u32,
    #[serde(default, deserialize_with = "de_opt_u32_positive")]
    pub bit_rate: Option<u32>,
    #[serde(default, deserialize_with = "de_opt_u32_positive")]
    pub bit_depth: Option<u32>,
    #[serde(default, deserialize_with = "de_opt_u32_positive")]
    pub sampling_rate: Option<u32>,
    pub suffix: Option<String>,
    pub content_type: Option<String>,
    pub size: Option<u64>,
    #[serde(default, deserialize_with = "de_opt_u32_positive")]
    pub track: Option<u32>,
    #[serde(default, deserialize_with = "de_opt_u32_positive")]
    pub disc_number: Option<u32>,
    #[serde(default, deserialize_with = "de_opt_u32_positive")]
    pub year: Option<u32>,
    pub genre: Option<String>,
    pub starred: Option<String>,
    pub created: Option<String>,
}

impl SongDto {
    pub fn into_model(self) -> Track {
        Track {
            id: self.id,
            title: if self.title.is_empty() {
                "Untitled".into()
            } else {
                self.title
            },
            artist: if self.artist.is_empty() {
                "Unknown Artist".into()
            } else {
                self.artist
            },
            artist_id: self.artist_id,
            album: if self.album.is_empty() {
                "Single".into()
            } else {
                self.album
            },
            album_id: self.album_id,
            cover_art: self.cover_art,
            duration_secs: self.duration,
            bit_rate: self.bit_rate,
            bit_depth: self.bit_depth,
            sampling_rate: self.sampling_rate,
            suffix: self.suffix,
            content_type: self.content_type,
            size_bytes: self.size,
            track_number: self.track,
            disc_number: self.disc_number,
            year: self.year,
            genre: self.genre,
            starred: self.starred.is_some(),
            created: self.created,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct PlaylistsContainer {
    #[serde(default)]
    pub playlist: Vec<PlaylistDto>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistDto {
    #[serde(deserialize_with = "de_string_or_num")]
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub comment: Option<String>,
    pub owner: Option<String>,
    #[serde(default)]
    pub public: bool,
    #[serde(default, deserialize_with = "de_u32_lenient")]
    pub song_count: u32,
    #[serde(default, deserialize_with = "de_u32_lenient")]
    pub duration: u32,
    #[serde(default, deserialize_with = "de_opt_string_or_num")]
    pub cover_art: Option<String>,
    #[serde(default)]
    pub entry: Vec<SongDto>,
}

impl PlaylistDto {
    pub fn to_summary(&self) -> PlaylistSummary {
        PlaylistSummary {
            id: self.id.clone(),
            name: self.name.clone(),
            comment: self.comment.clone(),
            owner: self.owner.clone(),
            public: self.public,
            song_count: if self.song_count > 0 {
                self.song_count
            } else {
                self.entry.len() as u32
            },
            duration_secs: self.duration,
            cover_art: self.cover_art.clone(),
        }
    }

    pub fn into_detail(self) -> PlaylistDetail {
        let summary = self.to_summary();
        let songs = self.entry.into_iter().map(SongDto::into_model).collect();
        PlaylistDetail { summary, songs }
    }
}

#[derive(Debug, Deserialize)]
pub struct SearchResult3Dto {
    #[serde(default)]
    pub artist: Vec<ArtistDto>,
    #[serde(default)]
    pub album: Vec<AlbumDto>,
    #[serde(default)]
    pub song: Vec<SongDto>,
}

#[derive(Debug, Deserialize)]
pub struct Starred2Dto {
    #[serde(default)]
    pub artist: Vec<ArtistDto>,
    #[serde(default)]
    pub album: Vec<AlbumDto>,
    #[serde(default)]
    pub song: Vec<SongDto>,
}

#[derive(Debug, Deserialize)]
pub struct GenresContainer {
    #[serde(default)]
    pub genre: Vec<GenreDto>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenreDto {
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub song_count: u32,
    #[serde(default)]
    pub album_count: u32,
}

impl GenreDto {
    pub fn into_model(self) -> GenreItem {
        GenreItem {
            name: self.value,
            song_count: self.song_count,
            album_count: self.album_count,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsListDto {
    #[serde(default)]
    pub structured_lyrics: Vec<StructuredLyricsDto>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StructuredLyricsDto {
    #[serde(default)]
    pub synced: bool,
    #[serde(default)]
    pub line: Vec<StructuredLineDto>,
}

#[derive(Debug, Deserialize)]
pub struct StructuredLineDto {
    pub start: Option<i64>,
    #[serde(default)]
    pub value: String,
}

#[derive(Debug, Deserialize)]
pub struct ClassicLyricsDto {
    pub value: Option<String>,
}

impl StructuredLyricsDto {
    pub fn into_model(self) -> TrackLyrics {
        let lines: Vec<LyricLine> = self
            .line
            .into_iter()
            .map(|l| LyricLine {
                start_ms: l.start,
                text: l.value,
            })
            .collect();
        let plain_text = lines
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        TrackLyrics {
            synced: self.synced,
            lines,
            plain_text,
        }
    }
}
