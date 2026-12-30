import {
  AnalyticsQueryOptions,
  AnalyticsSortBy,
  Artist,
  ExtensionApi,
  GetAnalyticsRequest,
  GetListeningHistoryRequest,
  GetTopArtistsRequest,
  InnerSong,
  Song,
  SongAnalytics,
} from "wasm-extension-js";
import { extractVideoId, sanitizeId } from "./model";
import { songIdentityKey } from "./parsers";

/** Default recommendation response limit when unspecified or zero. */
export const DEFAULT_RECOMMENDATIONS_LIMIT = 30;
/** Maximum recommendation response limit allowed per request. */
export const MAX_RECOMMENDATIONS_LIMIT = 50;
/** Maximum number of diverse seed songs expanded per request. */
export const MAX_ANALYTICS_SEEDS = 4;

const PACKAGE_NAME = "app.moosync.youtube.js";
const MAX_RECENT_HISTORY_SEEDS = 4;
const STRICT_VIDEO_ID_RE = /^[a-zA-Z0-9_-]{11}$/;
const KNOWN_YOUTUBE_PREFIXES = [
  "extension://app.moosync.youtube_js/",
  "extension://moosync.youtube/",
  "extension://moosync.youtubedl/",
  "app.moosync.youtube.js:",
  "app.moosync.youtube_js:",
  "moosync.youtube:",
  "youtube_js:",
  "youtube:",
];

/** Extracts a video ID only when `raw` is a YouTube-prefixed ID, YouTube URL, or strict 11-char ID. */
export function extractKnownYoutubeVideoId(raw: string): string | undefined {
  const trimmed = raw.trim();
  if (!trimmed) {
    return undefined;
  }
  const hasKnownPrefix = KNOWN_YOUTUBE_PREFIXES.some((prefix) =>
    trimmed.startsWith(prefix),
  );
  const isYoutubeUrl =
    trimmed.includes("youtube.com") || trimmed.includes("youtu.be");
  if (hasKnownPrefix || isYoutubeUrl) {
    const clean = sanitizeId(trimmed);
    if (STRICT_VIDEO_ID_RE.test(clean)) {
      return clean;
    }
    if (isYoutubeUrl) {
      const extracted = extractVideoId(trimmed);
      return STRICT_VIDEO_ID_RE.test(extracted) ? extracted : undefined;
    }
    return undefined;
  }
  return STRICT_VIDEO_ID_RE.test(trimmed) ? trimmed : undefined;
}

/** Resolves the requested recommendation limit, defaulting to 30 and clamping to [1, 50]. */
export function resolveRecommendationLimit(limit?: number): number {
  if (limit === undefined || limit <= 0) {
    return DEFAULT_RECOMMENDATIONS_LIMIT;
  }
  return Math.min(Math.max(Math.floor(limit), 1), MAX_RECOMMENDATIONS_LIMIT);
}

/** Normalizes an incoming `title|artist` exclusion entry, returning undefined if empty. */
export function normalizeIdentityKey(raw: string): string | undefined {
  const sepIndex = raw.indexOf("|");
  const title = (sepIndex >= 0 ? raw.slice(0, sepIndex) : raw)
    .trim()
    .replace(/\s+/g, " ")
    .toLowerCase();
  const artist = (sepIndex >= 0 ? raw.slice(sepIndex + 1) : "")
    .trim()
    .replace(/\s+/g, " ")
    .toLowerCase();
  const key = `${title}|${artist}`;
  return key === "|" ? undefined : key;
}

/** Returns true when analytics show strong positive engagement (playlist add, replay, or upvote). */
export function hasStrongPositiveSignal(item: SongAnalytics): boolean {
  return (
    item.playlistAddCount > 0n || item.replayCount > 0n || item.feedback > 0
  );
}

/** Returns true when an analytics track is eligible to seed recommendations. */
export function isEligibleAnalyticsSeed(item: SongAnalytics): boolean {
  if (item.feedback < 0) {
    return false;
  }
  return hasStrongPositiveSignal(item) || item.playCount > item.skipCount;
}

/** Selects up to `maxSeeds` songs while preferring distinct primary artists. */
export function sampleDiverseSeeds(songs: Song[], maxSeeds: number): Song[] {
  const seeds: Song[] = [];
  const seenArtists = new Set<string>();
  const step = Math.max(1, Math.floor(songs.length / Math.max(1, maxSeeds)));

  for (let i = 0; i < songs.length && seeds.length < maxSeeds; i += step) {
    const candidate = songs[i];
    const artistName = (candidate.artists[0]?.artistName ?? "")
      .trim()
      .toLowerCase();
    if (!artistName || !seenArtists.has(artistName)) {
      seeds.push(candidate);
      if (artistName) {
        seenArtists.add(artistName);
      }
    }
  }

  for (const candidate of songs) {
    if (seeds.length >= maxSeeds) {
      break;
    }
    if (!seeds.includes(candidate)) {
      seeds.push(candidate);
    }
  }

  return seeds;
}

/** Interleaves two song lists round-robin so both sources remain represented. */
export function interleaveSongs(primary: Song[], secondary: Song[]): Song[] {
  const out: Song[] = [];
  const maxLen = Math.max(primary.length, secondary.length);
  for (let i = 0; i < maxLen; i += 1) {
    if (i < primary.length) {
      out.push(primary[i]);
    }
    if (i < secondary.length) {
      out.push(secondary[i]);
    }
  }
  return out;
}

/** Deduplicating recommendation collector pre-seeded with seeds and host exclusions. */
export class RecommendationCollector {
  private readonly results: Song[] = [];
  private readonly seenIds = new Set<string>();
  private readonly seenKeys = new Set<string>();
  private readonly limit: number;

  constructor(
    seedSongs: Song[],
    excludeSongIds: string[],
    excludeTitlesArtists: string[],
    limit: number,
  ) {
    this.limit = limit;
    for (const song of seedSongs) {
      const id = extractKnownYoutubeVideoId(song.song?.id ?? "");
      if (id) {
        this.seenIds.add(id);
      }
      const key = songIdentityKey(song);
      if (key !== "|") {
        this.seenKeys.add(key);
      }
    }
    for (const rawId of excludeSongIds) {
      const id = extractKnownYoutubeVideoId(rawId);
      if (id) {
        this.seenIds.add(id);
      }
    }
    for (const rawKey of excludeTitlesArtists) {
      const key = normalizeIdentityKey(rawKey);
      if (key) {
        this.seenKeys.add(key);
      }
    }
  }

  /** Filters a list of songs against seeds, host exclusions, and limit. */
  static filter(
    songs: Song[],
    seedSongs: Song[],
    excludeSongIds: string[],
    excludeTitlesArtists: string[],
    limit: number,
  ): Song[] {
    const collector = new RecommendationCollector(
      seedSongs,
      excludeSongIds,
      excludeTitlesArtists,
      limit,
    );
    collector.extendUnique(songs);
    return collector.intoSongs();
  }

  /** Returns true when the collector has reached its configured limit. */
  isFull(): boolean {
    return this.results.length >= this.limit;
  }

  /** Appends `song` if under limit and unseen by video ID or `title|artist`. */
  pushUnique(song: Song): void {
    if (this.isFull()) {
      return;
    }
    const id = extractKnownYoutubeVideoId(song.song?.id ?? "");
    const key = songIdentityKey(song);
    if ((id && this.seenIds.has(id)) || (key !== "|" && this.seenKeys.has(key))) {
      return;
    }
    if (id) {
      this.seenIds.add(id);
    }
    if (key !== "|") {
      this.seenKeys.add(key);
    }
    this.results.push(song);
  }

  /** Appends unique songs from `songs` until reaching the collector limit. */
  extendUnique(songs: Song[]): void {
    for (const song of songs) {
      if (this.isFull()) {
        break;
      }
      this.pushUnique(song);
    }
  }

  /** Returns the accumulated unique songs. */
  intoSongs(): Song[] {
    return this.results;
  }
}

/** Returns a stable deduplication key for an analytics or history seed song. */
function seedDedupKey(explicitId: string, song: Song): string {
  const trimmed = explicitId.trim();
  if (trimmed) {
    return trimmed;
  }
  const songId = (song.song?.id ?? "").trim();
  if (songId) {
    return songId;
  }
  return songIdentityKey(song);
}

/** Appends eligible analytics songs, prioritizing tracks with strong positive signals first. */
function appendAnalyticsItems(
  items: SongAnalytics[],
  seeds: Song[],
  seenSongIds: Set<string>,
  maxPool: number,
): void {
  const prioritized: SongAnalytics[] = [];
  const regular: SongAnalytics[] = [];
  for (const item of items) {
    if (!isEligibleAnalyticsSeed(item)) {
      continue;
    }
    if (hasStrongPositiveSignal(item)) {
      prioritized.push(item);
    } else {
      regular.push(item);
    }
  }
  for (const item of [...prioritized, ...regular]) {
    if (seeds.length >= maxPool) {
      break;
    }
    if (item.song) {
      const dedupKey = seedDedupKey(item.songId, item.song);
      if (dedupKey !== "|" && !seenSongIds.has(dedupKey)) {
        seenSongIds.add(dedupKey);
        seeds.push(item.song);
      }
    }
  }
}

/** Queries Moosync affinity analytics, optionally scoped to an extension package name. */
async function fetchAffinityAnalytics(
  api: ExtensionApi,
  extension: string | undefined,
  limit: number,
): Promise<SongAnalytics[]> {
  try {
    const resp = await api.getAnalytics(
      new GetAnalyticsRequest({
        options: new AnalyticsQueryOptions({
          limit,
          sortBy: AnalyticsSortBy.AFFINITY,
          extension,
          excludeSkipped: true,
          excludeDismissed: true,
        }),
      }),
    );
    return resp?.songs ?? [];
  } catch (err) {
    console.warn("getAnalytics failed during recommendation seeding", err);
    return [];
  }
}

/** Appends non-skipped recent listening history, preferring replayed and completed tracks. */
async function appendRecentHistory(
  api: ExtensionApi,
  seeds: Song[],
  seenSongIds: Set<string>,
  maxPool: number,
): Promise<void> {
  try {
    const history = await api.getListeningHistory(
      new GetListeningHistoryRequest({
        options: new AnalyticsQueryOptions({
          limit: 15,
          excludeSkipped: true,
          excludeDismissed: true,
        }),
      }),
    );
    const entries = (history?.entries ?? []).filter((e) => !e.skipped);
    const preferred = entries.filter((e) => e.replayed || e.completed);
    const other = entries.filter((e) => !e.replayed && !e.completed);
    let addedHistory = 0;
    for (const entry of [...preferred, ...other]) {
      if (seeds.length >= maxPool || addedHistory >= MAX_RECENT_HISTORY_SEEDS) {
        break;
      }
      if (entry.song) {
        const dedupKey = seedDedupKey(entry.songId, entry.song);
        if (dedupKey !== "|" && !seenSongIds.has(dedupKey)) {
          seenSongIds.add(dedupKey);
          seeds.push(entry.song);
          addedHistory += 1;
        }
      }
    }
  } catch (err) {
    console.warn("getListeningHistory failed during recommendation seeding", err);
  }
}

/** Appends synthetic artist seeds from top affinity artists when track seeds are sparse. */
async function appendTopArtistSeeds(
  api: ExtensionApi,
  seeds: Song[],
): Promise<void> {
  try {
    const topArtists = await api.getTopArtists(
      new GetTopArtistsRequest({
        options: new AnalyticsQueryOptions({
          limit: 4,
          sortBy: AnalyticsSortBy.AFFINITY,
          excludeSkipped: true,
          excludeDismissed: true,
        }),
      }),
    );
    for (const artist of topArtists?.artists ?? []) {
      const name = artist.artistName.trim();
      if (!name) {
        continue;
      }
      seeds.push(
        new Song({
          song: new InnerSong({ title: name }),
          artists: [
            new Artist({
              artistId: artist.artistId || undefined,
              artistName: name,
            }),
          ],
        }),
      );
    }
  } catch (err) {
    console.warn("getTopArtists failed during recommendation seeding", err);
  }
}

/** Builds up to 4 diverse seed songs from native-first and cross-provider analytics and history. */
export async function buildAnalyticsSeeds(api: ExtensionApi): Promise<Song[]> {
  const maxPool = 10;
  const seeds: Song[] = [];
  const seenSongIds = new Set<string>();

  const nativeItems = await fetchAffinityAnalytics(api, PACKAGE_NAME, 8);
  appendAnalyticsItems(nativeItems, seeds, seenSongIds, maxPool);

  if (seeds.length < maxPool) {
    await appendRecentHistory(api, seeds, seenSongIds, maxPool);
  }

  if (seeds.length < maxPool) {
    const crossItems = await fetchAffinityAnalytics(api, undefined, 8);
    appendAnalyticsItems(crossItems, seeds, seenSongIds, maxPool);
  }

  if (seeds.length < 3) {
    await appendTopArtistSeeds(api, seeds);
  }

  return sampleDiverseSeeds(seeds, MAX_ANALYTICS_SEEDS);
}
