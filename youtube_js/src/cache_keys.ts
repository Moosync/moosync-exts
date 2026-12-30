export const SEARCH_PREFIX = "search:";
export const PLAYBACK_PREFIX = "playback:";
export const PLAYBACK_OFFLINE_PREFIX = "playback_offline:";
export const FALLBACK_MATCH_PREFIX = "fallback_match:";
export const PLAYLIST_SONGS_PREFIX = "playlist_songs:";
export const ARTIST_SONGS_PREFIX = "artist_songs:";
export const ALBUM_SONGS_PREFIX = "album_songs:";
export const USER_PLAYLISTS_KEY = "user_playlists";
export const RECOMMENDATIONS_PREFIX = "recommendations:";
/** Cache TTL in seconds for Explore recommendations (1 hour). */
export const RECOMMENDATIONS_EXPLORE_TTL_SECONDS = 3600;
/** Cache TTL in seconds for history-seeded recommendations (30 minutes). */
export const RECOMMENDATIONS_HISTORY_TTL_SECONDS = 1800;

export function searchCacheKey(query: string): string {
  return `${SEARCH_PREFIX}${query.trim().toLowerCase()}`;
}

export function playbackCacheKey(videoId: string): string {
  return `${PLAYBACK_PREFIX}${videoId}`;
}

export function playbackOfflineCacheKey(videoId: string): string {
  return `${PLAYBACK_OFFLINE_PREFIX}${videoId}`;
}

export function fallbackMatchCacheKey(query: string): string {
  return `${FALLBACK_MATCH_PREFIX}${query.trim().toLowerCase()}`;
}

function paginatedKey(prefix: string, id: string, pageToken?: string): string {
  const trimmed = pageToken?.trim();
  return trimmed ? `${prefix}${id}:p:${trimmed}` : `${prefix}${id}`;
}

export function playlistSongsCacheKey(
  playlistId: string,
  pageToken?: string,
): string {
  return paginatedKey(PLAYLIST_SONGS_PREFIX, playlistId, pageToken);
}

export function artistSongsCacheKey(
  artistId: string,
  pageToken?: string,
): string {
  return paginatedKey(ARTIST_SONGS_PREFIX, artistId, pageToken);
}

export function albumSongsCacheKey(
  albumId: string,
  pageToken?: string,
): string {
  return paginatedKey(ALBUM_SONGS_PREFIX, albumId, pageToken);
}

export function userPlaylistsCacheKey(): string {
  return USER_PLAYLISTS_KEY;
}

/** Returns the Explore recommendations cache key scoped by login status. */
export function recommendationsExploreCacheKey(authStatus: string): string {
  return `${RECOMMENDATIONS_PREFIX}${authStatus}:explore`;
}

/** Returns the history-seeded recommendations cache key scoped by login status. */
export function recommendationsHistoryCacheKey(
  authStatus: string,
  historyKey: string,
): string {
  return `${RECOMMENDATIONS_PREFIX}${authStatus}:history:${historyKey}`;
}
