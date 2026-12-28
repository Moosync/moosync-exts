export const SEARCH_PREFIX = "search:";
export const PLAYBACK_PREFIX = "playback:";
export const PLAYLIST_SONGS_PREFIX = "playlist_songs:";
export const ARTIST_SONGS_PREFIX = "artist_songs:";
export const ALBUM_SONGS_PREFIX = "album_songs:";
export const USER_PLAYLISTS_KEY = "user_playlists";
export const RECOMMENDATIONS_PREFIX = "recommendations:";

export function searchCacheKey(query: string): string {
  return `${SEARCH_PREFIX}${query.trim().toLowerCase()}`;
}

export function playbackCacheKey(videoId: string): string {
  return `${PLAYBACK_PREFIX}${videoId}`;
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

export function recommendationsCacheKey(
  authStatus: string,
  historyKey?: string,
): string {
  return historyKey
    ? `${RECOMMENDATIONS_PREFIX}${authStatus}:${historyKey}`
    : `${RECOMMENDATIONS_PREFIX}${authStatus}`;
}
