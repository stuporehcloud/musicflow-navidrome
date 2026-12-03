use crate::db::NaviDatabase;
use crate::error::NaviResult;
use crate::models::WishlistItem;
use crate::subsonic::SubsonicClient;

/// Local SQLite wishlist ("Desiderati") that checks whether desired songs or albums
/// have become available on the user's Navidrome server via `search3`.
/// Contains zero references to external trackers or scraping services.
pub struct WishlistService {
    db: NaviDatabase,
}

impl WishlistService {
    pub fn new(db: NaviDatabase) -> Self {
        Self { db }
    }

    pub fn add_item(
        &self,
        title: &str,
        artist: &str,
        item_kind: &str,
        notes: &str,
    ) -> NaviResult<i64> {
        self.db.add_wishlist_item(title, artist, item_kind, notes)
    }

    pub fn remove_item(&self, id: i64) -> NaviResult<()> {
        self.db.delete_wishlist_item(id)
    }

    pub fn list_items(&self) -> NaviResult<Vec<WishlistItem>> {
        self.db.list_wishlist()
    }

    /// Queries Navidrome `search3` for each wishlist entry and marks matches as `AvailableOnServer`.
    pub async fn check_availability(&self, client: &SubsonicClient) -> NaviResult<Vec<WishlistItem>> {
        let items = self.db.list_wishlist()?;
        for item in &items {
            let query = if item.artist.trim().is_empty() {
                item.title.clone()
            } else {
                format!("{} {}", item.artist, item.title)
            };
            if let Ok(results) = client.search3(&query, 5, 10, 15).await {
                let title_l = item.title.to_lowercase();
                let artist_l = item.artist.to_lowercase();

                let matched_song = results.songs.iter().find(|s| {
                    s.title.to_lowercase().contains(&title_l)
                        && (artist_l.is_empty() || s.artist.to_lowercase().contains(&artist_l))
                });

                if let Some(song) = matched_song {
                    let badge = song.quality_badge();
                    self.db.update_wishlist_match(
                        item.id,
                        Some(&song.id),
                        song.album_id.as_deref(),
                        Some(&badge),
                    )?;
                    continue;
                }

                let matched_album = results.albums.iter().find(|a| {
                    a.name.to_lowercase().contains(&title_l)
                        && (artist_l.is_empty() || a.artist.to_lowercase().contains(&artist_l))
                });

                if let Some(album) = matched_album {
                    self.db.update_wishlist_match(
                        item.id,
                        None,
                        Some(&album.id),
                        Some("ALBUM"),
                    )?;
                } else {
                    self.db.update_wishlist_match(item.id, None, None, None)?;
                }
            }
        }
        self.db.list_wishlist()
    }
}
