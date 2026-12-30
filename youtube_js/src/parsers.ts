import { Playlist, Song, SongType } from "wasm-extension-js";
import { YTNodes } from "youtubei.js";
import {
  formatThumbnailUrl,
  normalizePlaylistId,
  parsePlaylist,
  parseSong,
  sanitizeId,
} from "./model";

export function isRecord(val: unknown): val is Record<string, unknown> {
  return typeof val === "object" && val !== null && !Array.isArray(val);
}

export function getString(obj: unknown, key: string): string | undefined {
  if (!isRecord(obj)) return undefined;
  const val = obj[key];
  return typeof val === "string" ? val : undefined;
}

export function getNumber(obj: unknown, key: string): number | undefined {
  if (!isRecord(obj)) return undefined;
  const val = obj[key];
  return typeof val === "number" ? val : undefined;
}

export function getRecord(
  obj: unknown,
  key: string,
): Record<string, unknown> | undefined {
  if (!isRecord(obj)) return undefined;
  const val = obj[key];
  return isRecord(val) ? val : undefined;
}

export function getArray(obj: unknown, key: string): unknown[] | undefined {
  if (!isRecord(obj)) return undefined;
  const val = obj[key];
  return Array.isArray(val) ? val : undefined;
}

export function extractMusicPlaylistSongs(items: unknown[]): Song[] {
  const songs: Song[] = [];
  for (const item of items) {
    if (item instanceof YTNodes.MusicResponsiveListItem) {
      const parsed = parseSong(item);
      if (parsed) songs.push(parsed);
    }
  }
  return songs;
}

export function extractYtPlaylistSongs(items: unknown[]): Song[] {
  const songs: Song[] = [];
  for (const item of items) {
    if (item instanceof YTNodes.PlaylistVideo) {
      const parsed = parseSong(item);
      if (parsed) songs.push(parsed);
    }
  }
  return songs;
}

export function extractShelfSongs(contents: unknown[]): Song[] {
  const songs: Song[] = [];
  for (const item of contents) {
    if (
      item instanceof YTNodes.MusicResponsiveListItem ||
      item instanceof YTNodes.MusicTwoRowItem
    ) {
      const parsed = parseSong(item);
      if (parsed) songs.push(parsed);
    }
  }
  return songs;
}

export function extractArtistSectionSongs(sections: unknown[]): Song[] {
  const songs: Song[] = [];
  for (const sec of sections) {
    if (
      sec instanceof YTNodes.MusicShelf ||
      sec instanceof YTNodes.MusicCarouselShelf
    ) {
      songs.push(...extractShelfSongs(sec.contents));
    }
  }
  return songs;
}

function parseTvTilePlaylist(tile: unknown): Playlist | undefined {
  const onSelect = getRecord(tile, "onSelectCommand");
  const browse = getRecord(onSelect, "browseEndpoint");
  const rawBrowseId = getString(browse, "browseId");
  if (!rawBrowseId) return undefined;

  const id = normalizePlaylistId(rawBrowseId);
  if (!id) return undefined;

  const meta = getRecord(tile, "metadata");
  const tileMeta = getRecord(meta, "tileMetadataRenderer");
  const titleObj = getRecord(tileMeta, "title");
  let title = getString(titleObj, "simpleText");
  if (!title) {
    const runs = getArray(titleObj, "runs");
    if (runs) {
      title = runs.map((r) => getString(r, "text") ?? "").join("");
    }
  }

  const header = getRecord(tile, "header");
  const tileHeader = getRecord(header, "tileHeaderRenderer");
  const thumbObj = getRecord(tileHeader, "thumbnail");
  const thumbs = getArray(thumbObj, "thumbnails");
  const bestThumbUrl =
    thumbs && thumbs.length > 0
      ? getString(thumbs[thumbs.length - 1], "url")
      : undefined;

  let songCount = 0;
  const overlays = getArray(tileHeader, "thumbnailOverlays") ?? [];
  for (const overlay of overlays) {
    const timeStatus = getRecord(overlay, "thumbnailOverlayTimeStatusRenderer");
    const textObj = getRecord(timeStatus, "text");
    const runs = getArray(textObj, "runs");
    const countStr =
      runs && runs.length > 0 ? getString(runs[0], "text") : undefined;
    if (countStr) {
      songCount = parseInt(countStr.replace(/,/g, ""), 10) || 0;
      break;
    }
  }

  return new Playlist({
    playlistId: `youtube-playlist:${id}`,
    playlistName: title,
    playlistCoverpath: formatThumbnailUrl(bestThumbUrl),
    playlistSongCount: songCount,
  });
}

export function extractTvBrowsePlaylists(node: unknown, out: Playlist[]): void {
  if (Array.isArray(node)) {
    for (const item of node) {
      extractTvBrowsePlaylists(item, out);
    }
    return;
  }
  if (!isRecord(node)) return;
  if ("tileRenderer" in node) {
    const parsed = parseTvTilePlaylist(node.tileRenderer);
    if (parsed) out.push(parsed);
    return;
  }
  for (const value of Object.values(node)) {
    extractTvBrowsePlaylists(value, out);
  }
}

export function parseLibraryPlaylistItem(item: unknown): Playlist | undefined {
  if (
    item instanceof YTNodes.MusicTwoRowItem ||
    item instanceof YTNodes.Playlist ||
    item instanceof YTNodes.GridPlaylist ||
    item instanceof YTNodes.GridShow ||
    item instanceof YTNodes.LockupView ||
    item instanceof YTNodes.MusicResponsiveListItem
  ) {
    return parsePlaylist(item);
  }
  return undefined;
}

export function extractLibraryItems(sections: unknown[]): unknown[] {
  const items: unknown[] = [];
  for (const section of sections) {
    if (section && typeof section === "object") {
      if ("items" in section && Array.isArray(section.items)) {
        items.push(...section.items);
      }
      if ("contents" in section && Array.isArray(section.contents)) {
        items.push(...section.contents);
      }
    }
  }
  return items;
}

export function isYoutubeSong(song: Song): boolean {
  const ext = song.song?.extension ?? "";
  const isYoutubeOrigin =
    !ext ||
    ext === "app.moosync.youtube.js" ||
    ext === "youtube_js" ||
    ext === "youtube";
  const isYoutubeType = song.song?.type !== SongType.SPOTIFY;
  const rawId =
    song.song?.id ?? song.song?.playbackUrl?.url ?? song.song?.url ?? "";
  const cleanId = sanitizeId(rawId);
  const isYoutubeUrlOrStrictId =
    /^[a-zA-Z0-9_-]{11}$/.test(cleanId) ||
    cleanId.includes("youtube.com") ||
    cleanId.includes("youtu.be");
  return isYoutubeOrigin && isYoutubeType && isYoutubeUrlOrStrictId;
}

/** Formats a normalized `title|artist` deduplication key for a song. */
export function songIdentityKey(song: Song): string {
  const title = (song.song?.title ?? "")
    .trim()
    .replace(/\s+/g, " ")
    .toLowerCase();
  const artist = (song.artists[0]?.artistName ?? "")
    .trim()
    .replace(/\s+/g, " ")
    .toLowerCase();
  return `${title}|${artist}`;
}

/** Builds a deterministic FNV-1a fingerprint from up to 15 ordered seed songs. */
export function buildHistoryFingerprint(relatedSongs: Song[]): string {
  const parts = relatedSongs.slice(0, 15).map((s) => {
    const id = sanitizeId(s.song?.id ?? "").trim();
    if (id) return id;
    const key = songIdentityKey(s);
    return key === "|" ? "" : key;
  });
  let hash = 2166136261;
  const joined = parts.join(",");
  for (let i = 0; i < joined.length; i++) {
    hash ^= joined.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  return (hash >>> 0).toString(36);
}
