//! What other crates use from the Radarr/Sonarr integration (05 §2).

use crate::error::Result;
use futures::future::BoxFuture;
use std::collections::HashMap;
use std::sync::Mutex;

/// Media sync with Radarr/Sonarr, implemented in `crates/integrations` (05 §2). Used by
/// webhooks, `/translate/content` and the sync jobs.
pub trait MediaSync: Send + Sync {
    /// Local movie id for a Radarr id, syncing that movie if it isn't stored yet. `None`
    /// when Radarr doesn't know it, it has no file, or any error occurs (logged) — the
    /// original's `0` (05 §2 “Get-or-sync by external id”).
    fn get_or_sync_movie(&self, radarr_id: i32) -> BoxFuture<'_, Option<i32>>;

    /// Local episode id for a Sonarr episode id, syncing its whole series (and on a 404
    /// all series) if needed; `None` as for movies (05 §2 “Get-or-sync by external id”).
    fn get_or_sync_episode(&self, sonarr_id: i32) -> BoxFuture<'_, Option<i32>>;

    /// Fetch and sync the current Radarr movie, even when it is already indexed.
    fn refresh_imported_movie(&self, radarr_id: i32) -> BoxFuture<'_, Result<Option<i32>>>;

    /// Refresh the Sonarr series once and return local IDs for the imported episodes.
    fn refresh_imported_episodes(
        &self,
        series_id: i32,
        episode_ids: Vec<i32>,
    ) -> BoxFuture<'_, Result<Vec<i32>>>;

    /// Full movie sync: upsert all movies, then delete movies Radarr no longer has (05 §2;
    /// 04 `SyncMovieJob`). Not configured → `Ok(())` without changes.
    fn sync_movies(&self) -> BoxFuture<'_, Result<()>>;

    /// Full show sync: upsert shows/seasons/episodes, then delete absent shows (05 §2; 04
    /// `SyncShowJob`). Not configured → `Ok(())` without changes.
    fn sync_shows(&self) -> BoxFuture<'_, Result<()>>;
}

/// A call recorded by [`FakeMediaSync`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FakeMediaSyncCall {
    /// `get_or_sync_movie(radarr_id)`.
    Movie(i32),
    /// `get_or_sync_episode(sonarr_id)`.
    Episode(i32),
    /// `refresh_imported_movie(radarr_id)`.
    RefreshMovie(i32),
    /// `refresh_imported_episodes(series_id, episode_ids)`.
    RefreshEpisodes(i32, Vec<i32>),
    /// `sync_movies()`.
    SyncMovies,
    /// `sync_shows()`.
    SyncShows,
}

/// In-memory [`MediaSync`]: external → local id tables set by the test; unknown ids
/// return `None`. Records every call.
#[derive(Debug, Default)]
pub struct FakeMediaSync {
    movies: HashMap<i32, i32>,
    episodes: HashMap<i32, i32>,
    calls: Mutex<Vec<FakeMediaSyncCall>>,
}

impl FakeMediaSync {
    /// No known media.
    pub fn new() -> Self {
        Self::default()
    }

    /// Builder: Radarr id → local movie id.
    pub fn with_movie(mut self, radarr_id: i32, local_id: i32) -> Self {
        self.movies.insert(radarr_id, local_id);
        self
    }

    /// Builder: Sonarr episode id → local episode id.
    pub fn with_episode(mut self, sonarr_id: i32, local_id: i32) -> Self {
        self.episodes.insert(sonarr_id, local_id);
        self
    }

    /// Calls so far, in order.
    pub fn calls(&self) -> Vec<FakeMediaSyncCall> {
        self.calls.lock().unwrap().clone()
    }

    fn record(&self, call: FakeMediaSyncCall) {
        self.calls.lock().unwrap().push(call);
    }
}

impl MediaSync for FakeMediaSync {
    fn get_or_sync_movie(&self, radarr_id: i32) -> BoxFuture<'_, Option<i32>> {
        self.record(FakeMediaSyncCall::Movie(radarr_id));
        let id = self.movies.get(&radarr_id).copied();
        Box::pin(async move { id })
    }

    fn get_or_sync_episode(&self, sonarr_id: i32) -> BoxFuture<'_, Option<i32>> {
        self.record(FakeMediaSyncCall::Episode(sonarr_id));
        let id = self.episodes.get(&sonarr_id).copied();
        Box::pin(async move { id })
    }

    fn refresh_imported_movie(&self, radarr_id: i32) -> BoxFuture<'_, Result<Option<i32>>> {
        self.record(FakeMediaSyncCall::RefreshMovie(radarr_id));
        let id = self.movies.get(&radarr_id).copied();
        Box::pin(async move { Ok(id) })
    }

    fn refresh_imported_episodes(
        &self,
        series_id: i32,
        episode_ids: Vec<i32>,
    ) -> BoxFuture<'_, Result<Vec<i32>>> {
        let ids = episode_ids
            .iter()
            .filter_map(|id| self.episodes.get(id).copied())
            .collect();
        self.record(FakeMediaSyncCall::RefreshEpisodes(series_id, episode_ids));
        Box::pin(async move { Ok(ids) })
    }

    fn sync_movies(&self) -> BoxFuture<'_, Result<()>> {
        self.record(FakeMediaSyncCall::SyncMovies);
        Box::pin(async { Ok(()) })
    }

    fn sync_shows(&self) -> BoxFuture<'_, Result<()>> {
        self.record(FakeMediaSyncCall::SyncShows);
        Box::pin(async { Ok(()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 05 §2: get-or-sync lookups and recorded calls.
    #[tokio::test]
    async fn fake_media_sync() {
        let sync = FakeMediaSync::new().with_movie(10, 1).with_episode(20, 2);
        let s: &dyn MediaSync = &sync;
        assert_eq!(s.get_or_sync_movie(10).await, Some(1));
        assert_eq!(s.get_or_sync_movie(11).await, None);
        assert_eq!(s.get_or_sync_episode(20).await, Some(2));
        s.sync_movies().await.unwrap();
        s.sync_shows().await.unwrap();
        assert_eq!(
            sync.calls(),
            [
                FakeMediaSyncCall::Movie(10),
                FakeMediaSyncCall::Movie(11),
                FakeMediaSyncCall::Episode(20),
                FakeMediaSyncCall::SyncMovies,
                FakeMediaSyncCall::SyncShows,
            ]
        );
    }
}
