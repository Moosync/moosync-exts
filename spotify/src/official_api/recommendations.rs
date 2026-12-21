use futures::StreamExt;
use moosync_edk::{types::Song, warn};
use rspotify::{
    clients::OAuthClient,
    model::{ArtistId, Market, SearchResult as RspotifySearchResult, SearchType},
    prelude::BaseClient,
};

use crate::recommendations::{
    MAX_RECOMMENDATIONS, RecommendationCollector, extract_spotify_raw_id, sample_diverse_seeds,
};

use super::{ApiClient, OfficialApiResult, mapper};

impl ApiClient {
    pub async fn get_suggestions(&self) -> OfficialApiResult<Vec<Song>> {
        let mut songs = Vec::new();
        let mut top_tracks = self.api_client.current_user_top_tracks(None);

        while songs.len() < 20 {
            match top_tracks.next().await {
                Some(Ok(track)) => songs.push(mapper::parse_track(track)),
                Some(Err(e)) => {
                    warn!("get_suggestions top_tracks error: {e}");
                    break;
                }
                None => break,
            }
        }

        Ok(songs)
    }

    pub async fn get_recommendations_for_songs(
        &self,
        related_songs: &[Song],
    ) -> OfficialApiResult<Vec<Song>> {
        if related_songs.is_empty() {
            return self.get_suggestions().await;
        }

        let mut collector = RecommendationCollector::from_history(related_songs, MAX_RECOMMENDATIONS);
        let seeds = sample_diverse_seeds(related_songs, 5);
        let (seed_artist_ids, seed_artist_names) = self.collect_seed_artists(&seeds).await;

        self.fetch_artist_top_tracks(&seed_artist_ids, &mut collector)
            .await;

        if collector.len() < 15 {
            self.supplement_with_artist_search(&seed_artist_names, &mut collector)
                .await;
        }

        if collector.is_empty() {
            return self.get_suggestions().await;
        }

        Ok(collector.into_songs())
    }

    async fn collect_seed_artists(
        &self,
        seeds: &[&Song],
    ) -> (Vec<ArtistId<'static>>, Vec<String>) {
        let mut seed_artist_ids: Vec<ArtistId<'static>> = Vec::new();
        let mut seed_artist_names: Vec<String> = Vec::new();

        for song in seeds {
            let mut has_artist_id = false;
            let mut has_artist_name = false;

            if let Some(artist) = song.artists.first() {
                if let Some(name) = artist.artist_name.as_deref() {
                    let trimmed = name.trim();
                    if !trimmed.is_empty() {
                        has_artist_name = true;
                        if !seed_artist_names
                            .iter()
                            .any(|n| n.eq_ignore_ascii_case(trimmed))
                        {
                            seed_artist_names.push(trimmed.to_string());
                        }
                    }
                }
                if let Some(aid) = artist.artist_id.as_deref() {
                    let raw = extract_spotify_raw_id(aid);
                    if let Ok(parsed) = ArtistId::from_id(raw) {
                        has_artist_id = true;
                        let owned = parsed.into_static();
                        if !seed_artist_ids.contains(&owned) {
                            seed_artist_ids.push(owned);
                        }
                    }
                }
            }

            if has_artist_id || has_artist_name {
                continue;
            }

            self.resolve_seed_artist_via_search(song, &mut seed_artist_ids)
                .await;
        }

        (seed_artist_ids, seed_artist_names)
    }

    async fn resolve_seed_artist_via_search(
        &self,
        song: &Song,
        seed_artist_ids: &mut Vec<ArtistId<'static>>,
    ) {
        let title = song
            .song
            .as_ref()
            .and_then(|s| s.title.as_deref())
            .unwrap_or("");
        let artist = song
            .artists
            .first()
            .and_then(|a| a.artist_name.as_deref())
            .unwrap_or("");
        let query = format!("{artist} {title}").trim().to_string();
        if query.is_empty() {
            return;
        }
        if let Ok(RspotifySearchResult::Tracks(tracks)) = self
            .api_client
            .search(&query, SearchType::Track, None, None, Some(3), Some(0))
            .await
            && let Some(first_track) = tracks.items.into_iter().next()
        {
            for artist in first_track.artists {
                if let Some(aid) = artist.id {
                    let owned = aid.into_static();
                    if !seed_artist_ids.contains(&owned) {
                        seed_artist_ids.push(owned);
                    }
                }
            }
        }
    }

    async fn fetch_artist_top_tracks(
        &self,
        seed_artist_ids: &[ArtistId<'static>],
        collector: &mut RecommendationCollector,
    ) {
        for artist_id in seed_artist_ids.iter().take(4) {
            if collector.is_full() {
                break;
            }
            if let Ok(tracks) = self
                .api_client
                .artist_top_tracks(artist_id.clone(), Some(Market::FromToken))
                .await
            {
                for track in tracks.into_iter().take(5) {
                    collector.push_unique(mapper::parse_track(track));
                }
            }
        }
    }

    async fn supplement_with_artist_search(
        &self,
        seed_artist_names: &[String],
        collector: &mut RecommendationCollector,
    ) {
        for artist_name in seed_artist_names.iter().take(3) {
            if collector.is_full() {
                break;
            }
            let query = format!("artist:{artist_name}");
            if let Ok(RspotifySearchResult::Tracks(tracks)) = self
                .api_client
                .search(&query, SearchType::Track, None, None, Some(6), Some(0))
                .await
            {
                for track in tracks.items {
                    collector.push_unique(mapper::parse_track(track));
                }
            }
        }
    }
}
