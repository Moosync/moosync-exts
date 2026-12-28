import {
  Artist,
  Duration,
  ExtensionAccountDetail,
  GetNetworkStatusRequest,
  GetSecureRequest,
  INFINITE_CACHE_TTL,
  OauthCallbackResponse,
  OpenExternalUrlRequest,
  PerformAccountLoginResponse,
  PlaybackDetailsRequestedResponse,
  Playlist,
  PreferenceData,
  RegisterOauthRequest,
  RequestedAlbumSongsResponse,
  RequestedArtistSongsResponse,
  RequestedPlaylistSongsResponse,
  RequestedPlaylistsResponse,
  RequestedRecommendationsResponse,
  RequestedSearchResultResponse,
  SetAccountRequest,
  SetSecureRequest,
  Song,
  SongType,
  Timestamp,
  getApi,
} from "wasm-extension-js";
import {
  extractPlaylistId,
  extractVideoId,
  formatThumbnailUrl,
  normalizePlaylistId,
  parseAlbum,
  parseArtist,
  parseMusicAlbumPage,
  parseMusicArtistPage,
  parseMusicPlaylistPage,
  parsePlaylist,
  parseSong,
  parseYoutubeChannel,
  parseYoutubePlaylistPage,
  sanitizeId,
} from "./model";
import { classifyQuery, YoutubeUrlTarget } from "./url_parser";
import {
  decodePageToken,
  extractAlbumNextToken,
  extractArtistShelfNextToken,
  extractMusicPlaylistNextToken,
  extractYtmBrowseContinuation,
  extractYtPlaylistContinuation,
  extractYtPlaylistNextToken,
} from "./pagination";
import {
  albumSongsCacheKey,
  artistSongsCacheKey,
  fallbackMatchCacheKey,
  playbackCacheKey,
  playbackOfflineCacheKey,
  playlistSongsCacheKey,
  recommendationsCacheKey,
  searchCacheKey,
  userPlaylistsCacheKey,
} from "./cache_keys";
import { PoTokenProvider } from "./po_token";

export { handle_extension_command } from "wasm-extension-js";
import { Innertube, OAuth2Tokens, Platform, Player, YTNodes } from "youtubei.js";

type Format = Awaited<ReturnType<Innertube["getStreamingData"]>>;

let extension: YoutubeJsExtension;
const api = getApi();
const CACHE_TTL_SECONDS = 3600;

interface PlaybackStreamFormat {
  itag?: number;
  lastModified?: string | number;
  xtags?: string;
  mimeType?: string;
  audioQuality?: string;
  bitrate?: number;
  approxDurationMs?: string | number;
  audioTrack?: {
    audioIsDefault?: boolean;
  };
  url?: string;
  signatureCipher?: string;
  cipher?: string;
}

interface PlaybackStreamCandidate {
  hlsManifestUrl?: string;
  serverAbrStreamingUrl?: string;
  expiresInSeconds?: string;
  formats?: PlaybackStreamFormat[];
  adaptiveFormats?: PlaybackStreamFormat[];
}

type StreamClient =
  | "VISIONOS"
  | "IOS"
  | "ANDROID"
  | "ANDROID_VR"
  | "TV"
  | "TV_EMBEDDED"
  | "WEB";

const CLIENT_PRIORITY: StreamClient[] = [
  "VISIONOS",
  "WEB",
];

const CLIENT_INFO_MAP: Record<StreamClient, { clientName: number; clientVersion: string }> = {
  VISIONOS: { clientName: 101, clientVersion: "0.1" },
  IOS: { clientName: 5, clientVersion: "20.10.4" },
  ANDROID: { clientName: 3, clientVersion: "20.10.38" },
  ANDROID_VR: { clientName: 28, clientVersion: "1.60.19" },
  TV: { clientName: 7, clientVersion: "7.20250319.10.00" },
  TV_EMBEDDED: { clientName: 85, clientVersion: "2.0" },
  WEB: { clientName: 1, clientVersion: "2.20250312.04.00" },
};

function selectSabrAudioFormat(
  streamingData: PlaybackStreamCandidate | undefined,
): PlaybackStreamFormat | undefined {
  const adaptive = streamingData?.adaptiveFormats;
  if (!adaptive) return undefined;

  const audioFormats = adaptive.filter(
    (f) =>
      f.mimeType?.startsWith("audio/") &&
      typeof f.itag === "number" &&
      f.lastModified !== undefined &&
      f.lastModified !== null,
  );
  if (audioFormats.length === 0) return undefined;

  audioFormats.sort((a, b) => {
    const aMp4 = a.mimeType?.startsWith("audio/mp4") ? 1 : 0;
    const bMp4 = b.mimeType?.startsWith("audio/mp4") ? 1 : 0;
    if (aMp4 !== bMp4) return bMp4 - aMp4;
    const aDefault = a.audioTrack?.audioIsDefault ? 1 : 0;
    const bDefault = b.audioTrack?.audioIsDefault ? 1 : 0;
    if (aDefault !== bDefault) return bDefault - aDefault;
    return (b.bitrate ?? 0) - (a.bitrate ?? 0);
  });
  return audioFormats[0];
}

function buildSabrStreamUrl(
  responseData: unknown,
  client: StreamClient,
  poToken?: string,
  decipheredUrl?: string,
): string | undefined {
  const streamingData = getRecord(responseData, "streamingData") as
    | PlaybackStreamCandidate
    | undefined;
  const serverAbrUrl =
    decipheredUrl ?? getString(streamingData, "serverAbrStreamingUrl");
  if (!serverAbrUrl) return undefined;

  const playerConfig = getRecord(responseData, "playerConfig");
  const mediaCommon = getRecord(playerConfig, "mediaCommonConfig");
  const ustreamerReq = getRecord(mediaCommon, "mediaUstreamerRequestConfig");
  const ustreamerConfig = getString(ustreamerReq, "videoPlaybackUstreamerConfig");
  if (!ustreamerConfig) return undefined;

  const format = selectSabrAudioFormat(streamingData);
  if (!format || format.itag === undefined || format.lastModified === undefined) {
    return undefined;
  }

  const params = new URLSearchParams({
    url: serverAbrUrl,
    ustreamer_config: ustreamerConfig,
    itag: String(format.itag),
    lmt: String(format.lastModified),
  });
  if (format.xtags) {
    params.set("xtags", format.xtags);
  }
  if (format.mimeType) {
    params.set("mime", format.mimeType);
  }
  if (poToken) {
    params.set("po_token", poToken);
  }
  const clientInfo = CLIENT_INFO_MAP[client];
  let clientVersion = clientInfo.clientVersion;
  try {
    const parsedSabrUrl = new URL(serverAbrUrl);
    const urlCver = parsedSabrUrl.searchParams.get("cver");
    if (urlCver) {
      clientVersion = urlCver;
    }
  } catch {
    // Keep fallback clientVersion from CLIENT_INFO_MAP
  }
  params.set("client_name", String(clientInfo.clientName));
  params.set("client_version", clientVersion);
  if (format.approxDurationMs !== undefined) {
    params.set("duration_ms", String(format.approxDurationMs));
  }

  return `sabr://stream?${params.toString()}`;
}
function collectAudioFormats(
  streamingData: PlaybackStreamCandidate | undefined,
  client: StreamClient,
): PlaybackStreamFormat[] {
  const candidates: PlaybackStreamFormat[] = [];

  if (streamingData?.formats) {
    for (const f of streamingData.formats) {
      if (
        (f.mimeType?.startsWith("audio/") ||
          (f.mimeType?.startsWith("video/") && f.audioQuality)) &&
        (f.url || f.signatureCipher || f.cipher)
      ) {
        candidates.push(f);
      }
    }
  }

  if (client !== "IOS" && streamingData?.adaptiveFormats) {
    const adaptiveAudio = streamingData.adaptiveFormats
      .filter(
        (f) =>
          f.mimeType?.startsWith("audio/") &&
          (f.url || f.signatureCipher || f.cipher),
      )
      .sort((a, b) => (b.bitrate ?? 0) - (a.bitrate ?? 0));
    candidates.push(...adaptiveAudio);
  }

  return candidates;
}

function extractMusicPlaylistSongs(items: unknown[]): Song[] {
  const songs: Song[] = [];
  for (const item of items) {
    if (item instanceof YTNodes.MusicResponsiveListItem) {
      const parsed = parseSong(item);
      if (parsed) songs.push(parsed);
    }
  }
  return songs;
}

function extractYtPlaylistSongs(items: unknown[]): Song[] {
  const songs: Song[] = [];
  for (const item of items) {
    if (item instanceof YTNodes.PlaylistVideo) {
      const parsed = parseSong(item);
      if (parsed) songs.push(parsed);
    }
  }
  return songs;
}

function extractShelfSongs(contents: unknown[]): Song[] {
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

function extractArtistSectionSongs(sections: unknown[]): Song[] {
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

function isRecord(val: unknown): val is Record<string, unknown> {
  return typeof val === "object" && val !== null && !Array.isArray(val);
}

function getString(obj: unknown, key: string): string | undefined {
  if (!isRecord(obj)) return undefined;
  const val = obj[key];
  return typeof val === "string" ? val : undefined;
}

function getRecord(
  obj: unknown,
  key: string,
): Record<string, unknown> | undefined {
  if (!isRecord(obj)) return undefined;
  const val = obj[key];
  return isRecord(val) ? val : undefined;
}

function getArray(obj: unknown, key: string): unknown[] | undefined {
  if (!isRecord(obj)) return undefined;
  const val = obj[key];
  return Array.isArray(val) ? val : undefined;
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

function extractTvBrowsePlaylists(node: unknown, out: Playlist[]): void {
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

function parseLibraryPlaylistItem(item: unknown): Playlist | undefined {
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

function extractLibraryItems(sections: unknown[]): unknown[] {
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

function isYoutubeSong(song: Song): boolean {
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

function songIdentityKey(song: Song): string {
  const title = (song.song?.title ?? "").trim().toLowerCase();
  const artist = (song.artists[0]?.artistName ?? "").trim().toLowerCase();
  return `${title}|${artist}`;
}

function buildHistoryFingerprint(relatedSongs: Song[]): string {
  const parts = relatedSongs.slice(0, 15).map((s) => {
    const id = sanitizeId(s.song?.id ?? "");
    if (id) return id;
    return songIdentityKey(s);
  });
  let hash = 2166136261;
  const joined = parts.join(",");
  for (let i = 0; i < joined.length; i++) {
    hash ^= joined.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  return (hash >>> 0).toString(36);
}

class YoutubeJsExtension {
  private innertube?: Innertube;
  private initPromise?: Promise<void>;
  private playerPromise?: Promise<Player | undefined>;
  private cachedUsername?: string;
  private poTokenProvider?: PoTokenProvider;
  private innertubeFetch?: typeof fetch;
  private baseFetch?: typeof Platform.shim.fetch;
  private hasRealVisitorData = false;

  public async init() {
    this.initPromise = this.performInit();
    await this.initPromise;
  }

  private async ensureReady(): Promise<void> {
    if (this.initPromise) {
      await this.initPromise;
    }
  }

  private async performInit() {
    this.register_api();
    if ((globalThis as unknown as { Intl: unknown }).Intl === undefined) {
      (globalThis as unknown as { Intl: unknown }).Intl = {
        DateTimeFormat: () => ({
          resolvedOptions: () => ({ timeZone: "UTC" }),
        }),
      };
    }

    Platform.load({
      ...Platform.shim,
      eval: (data, _env) => {
        // NOSONAR: YouTube.js requires dynamic function evaluation for player deciphering
        const fn = new Function(data.output);
        const res = fn();
        if (typeof res === "object" && res !== null) {
          return res;
        }
        return undefined;
      },
    });

    try {
      await api.registerOauth(
        new RegisterOauthRequest({ url: "app.moosync.youtube.js" }),
      );
      const baseFetch = Platform.shim.fetch;
      this.baseFetch = baseFetch;
      const fetchWithAuthFallback: typeof Platform.shim.fetch = async (
        input,
        init,
      ) => {
        const isReq = input instanceof Request;
        const clonedBody =
          isReq && typeof input.clone === "function" && input.body !== null
            ? await input.clone().text()
            : undefined;
        const reqHeaders = new Headers(
          init?.headers ?? (isReq ? input.headers : undefined),
        );
        const response = await baseFetch(input, init);
        if (
          response.status !== 400 &&
          response.status !== 401 &&
          response.status !== 403
        ) {
          return response;
        }
        if (
          !reqHeaders.has("authorization") &&
          !reqHeaders.has("Authorization")
        ) {
          return response;
        }
        reqHeaders.delete("authorization");
        reqHeaders.delete("Authorization");
        const retryInput = isReq ? input.url : input;
        const retryInit: RequestInit = isReq
          ? {
              method: init?.method ?? input.method,
              headers: reqHeaders,
              body: init?.body ?? clonedBody,
            }
          : { ...init, headers: reqHeaders };
        return baseFetch(retryInput, retryInit);
      };
      this.innertubeFetch = fetchWithAuthFallback as typeof fetch;
      this.poTokenProvider = new PoTokenProvider(baseFetch);
      this.innertube = await Innertube.create({
        timezone: "UTC",
        generate_session_locally: true,
        retrieve_innertube_config: false,
        retrieve_player: false,
        fetch: this.innertubeFetch,
      });

      this.innertube.session.on("auth-pending", async (data) => {
        if (data.verification_url) {
          await api.openExternalUrl(
            new OpenExternalUrlRequest({ url: data.verification_url }),
          );
        }
      });

      this.innertube.session.on("update-credentials", async ({ credentials }) => {
        if (credentials) {
          await this.save_tokens(credentials);
        }
      });

      const tokens = await this.load_tokens();
      if (tokens) {
        this.cachedUsername = await this.load_cached_username();
        if (!(await this.isOnline())) {
          await this.sync_account(Boolean(this.cachedUsername));
          return;
        }
        try {
          await this.innertube.session.signIn(tokens);
          await this.sync_account(Boolean(this.cachedUsername));
          return;
        } catch (error_) {
          console.error("failed to signIn with stored tokens", error_);
          if (!(await this.isOnline())) {
            await this.sync_account(Boolean(this.cachedUsername));
            return;
          }
        }
      }

      await this.sync_account(false);
    } catch (e) {
      console.error("failed to create innertube", e);
    }
  }

  private async isOnline(): Promise<boolean> {
    try {
      const status = await api.getNetworkStatus(new GetNetworkStatusRequest());
      return status?.isOnline ?? true;
    } catch (error_) {
      console.error("failed to query network status", error_);
      return true;
    }
  }

  private async loadOfflinePlayback(
    videoId: string,
    fallbackQuery: string,
  ): Promise<PlaybackDetailsRequestedResponse | undefined> {
    if (videoId) {
      const cached = await api.getCache(
        playbackOfflineCacheKey(videoId),
        PlaybackDetailsRequestedResponse,
      );
      if (cached && cached.url) {
        return cached;
      }
    }
    if (fallbackQuery) {
      const cached = await api.getCache(
        fallbackMatchCacheKey(fallbackQuery),
        PlaybackDetailsRequestedResponse,
      );
      if (cached && cached.url) {
        return cached;
      }
    }
    return undefined;
  }

  private async saveOfflinePlayback(
    videoId: string,
    resp: PlaybackDetailsRequestedResponse,
    fallbackQuery: string,
  ): Promise<void> {
    const offlineResp = new PlaybackDetailsRequestedResponse({
      url: resp.url,
      cacheKey: resp.cacheKey,
      duration: resp.duration,
    });
    await api.setCache(
      playbackOfflineCacheKey(videoId),
      offlineResp,
      INFINITE_CACHE_TTL,
    );
    if (fallbackQuery) {
      await api.setCache(
        fallbackMatchCacheKey(fallbackQuery),
        offlineResp,
        INFINITE_CACHE_TTL,
      );
    }
  }

  private async ensurePlayer(): Promise<Player | undefined> {
    if (!this.innertube) return undefined;
    if (this.innertube.session.player) {
      return this.innertube.session.player;
    }
    if (!this.playerPromise) {
      const session = this.innertube.session;
      this.playerPromise = Player.create(
        session.cache,
        session.http.fetch_function,
        session.po_token,
      )
        .then((player) => {
          session.player = player;
          return player;
        })
        .catch((err) => {
          console.error("failed to lazily create player", err);
          this.playerPromise = undefined;
          return undefined;
        });
    }
    return this.playerPromise;
  }

  private async save_tokens(tokens: OAuth2Tokens): Promise<void> {
    await api.setSecure("youtube_oauth_tokens", tokens);
  }

  private async load_tokens(): Promise<OAuth2Tokens | undefined> {
    return api.getSecure<OAuth2Tokens>("youtube_oauth_tokens");
  }

  private async save_cached_username(username?: string): Promise<void> {
    this.cachedUsername = username;
    if (username) {
      await api.setSecure("youtube_account_username", username);
    } else {
      await api.deleteSecure("youtube_account_username");
    }
  }

  private async load_cached_username(): Promise<string | undefined> {
    return api.getSecure<string>("youtube_account_username");
  }

  private async sync_account(useCachedUsername = false): Promise<void> {
    const loggedIn = this.innertube?.session.logged_in ?? false;
    let username = loggedIn && useCachedUsername ? this.cachedUsername : undefined;

    if (loggedIn && this.innertube && !username) {
      try {
        const info = await this.innertube.account.getInfo();
        const items = info.contents?.contents;
        const accountItem =
          items?.find(
            (i): i is YTNodes.AccountItem =>
              i.is(YTNodes.AccountItem) && i.is_selected,
          ) ??
          items?.find((i): i is YTNodes.AccountItem =>
            i.is(YTNodes.AccountItem),
          );
        username =
          accountItem?.account_name?.toString() ??
          accountItem?.channel_handle?.toString();
        if (username) {
          await this.save_cached_username(username);
        }
      } catch (e) {
        console.error("failed to fetch account info", e);
      }
    }

    await api.setAccount(
      new SetAccountRequest({
        account: new ExtensionAccountDetail({
          id: "youtube",
          name: "YouTube",
          packageName: "app.moosync.youtube_js",
          bgColor: "#FF0000",
          icon: "",
          loggedIn,
          username,
        }),
      }),
    );
  }

  private async fetchSongFromUrl(videoId: string): Promise<Song | undefined> {
    if (!this.innertube) return undefined;
    try {
      const trackInfo = await this.innertube.music.getInfo(videoId);
      return parseSong(trackInfo);
    } catch (error_) {
      console.error("music.getInfo failed", error_);
    }

    try {
      const videoInfo = await this.innertube.getInfo(videoId);
      return parseSong(videoInfo);
    } catch (error_) {
      console.error("getInfo failed", error_);
    }

    return undefined;
  }

  private async fetchArtistEntity(channelId: string): Promise<Artist | undefined> {
    if (!this.innertube) {
      return undefined;
    }
    try {
      const musicArtist = await this.innertube.music.getArtist(channelId);
      const parsed = parseMusicArtistPage(channelId, musicArtist);
      if (parsed) {
        return parsed;
      }
    } catch (error_) {
      console.error("music.getArtist failed", error_);
    }
    try {
      const channel = await this.innertube.getChannel(channelId);
      return parseYoutubeChannel(channelId, channel);
    } catch (error_) {
      console.error("getChannel failed", error_);
      return undefined;
    }
  }

  private async resolveUrlSearch(
    target: YoutubeUrlTarget,
  ): Promise<RequestedSearchResultResponse> {
    if (!this.innertube) {
      return new RequestedSearchResultResponse();
    }
    switch (target.kind) {
      case "song": {
        const song = await this.fetchSongFromUrl(target.videoId);
        return new RequestedSearchResultResponse({
          songs: song ? [song] : [],
        });
      }
      case "album": {
        try {
          const ytAlbum = await this.innertube.music.getAlbum(target.browseId);
          const album = parseMusicAlbumPage(target.browseId, ytAlbum);
          return new RequestedSearchResultResponse({
            albums: album ? [album] : [],
          });
        } catch (error_) {
          console.error("music.getAlbum failed", error_);
          return new RequestedSearchResultResponse();
        }
      }
      case "playlist": {
        if (target.playlistId.startsWith("OLAK5uy_")) {
          try {
            const ep = await this.innertube.resolveURL(target.rawUrl);
            const payload = isRecord(ep.payload) ? ep.payload : undefined;
            const browseId = getString(payload, "browseId");
            if (browseId && browseId.startsWith("MPREb_")) {
              const ytAlbum = await this.innertube.music.getAlbum(browseId);
              const album = parseMusicAlbumPage(browseId, ytAlbum);
              if (album) {
                return new RequestedSearchResultResponse({ albums: [album] });
              }
            }
          } catch (error_) {
            console.error("resolveURL for OLAK5uy_ playlist failed", error_);
          }
        }
        try {
          const musicPlaylist = await this.innertube.music.getPlaylist(
            target.playlistId,
          );
          const parsed = parseMusicPlaylistPage(
            target.playlistId,
            musicPlaylist,
          );
          if (parsed) {
            return new RequestedSearchResultResponse({ playlists: [parsed] });
          }
        } catch (error_) {
          console.error("music.getPlaylist failed", error_);
        }
        try {
          const ytPlaylist = await this.innertube.getPlaylist(
            target.playlistId,
          );
          const parsed = parseYoutubePlaylistPage(
            target.playlistId,
            ytPlaylist,
          );
          return new RequestedSearchResultResponse({
            playlists: parsed ? [parsed] : [],
          });
        } catch (error_) {
          console.error("getPlaylist failed", error_);
          return new RequestedSearchResultResponse();
        }
      }
      case "artist": {
        const artist = await this.fetchArtistEntity(target.channelId);
        return new RequestedSearchResultResponse({
          artists: artist ? [artist] : [],
        });
      }
      case "resolve_channel": {
        try {
          const ep = await this.innertube.resolveURL(target.rawUrl);
          const payload = isRecord(ep.payload) ? ep.payload : undefined;
          const browseId = getString(payload, "browseId");
          if (!browseId) {
            return new RequestedSearchResultResponse();
          }
          if (browseId.startsWith("MPREb_")) {
            const ytAlbum = await this.innertube.music.getAlbum(browseId);
            const album = parseMusicAlbumPage(browseId, ytAlbum);
            return new RequestedSearchResultResponse({
              albums: album ? [album] : [],
            });
          }
          const artist = await this.fetchArtistEntity(browseId);
          return new RequestedSearchResultResponse({
            artists: artist ? [artist] : [],
          });
        } catch (error_) {
          console.error("resolveURL for channel failed", error_);
          return new RequestedSearchResultResponse();
        }
      }
    }
  }

  private async fetchYtmContinuationPage(
    rawToken: string,
  ): Promise<{ songs: Song[]; nextPageToken?: string }> {
    if (!this.innertube) return { songs: [] };
    const page = await this.innertube.actions.execute("/browse", {
      client: "YTMUSIC",
      continuation: rawToken,
      parse: true,
    });
    const { items, nextPageToken } = extractYtmBrowseContinuation(page);
    return {
      songs: extractMusicPlaylistSongs(items),
      nextPageToken,
    };
  }

  private async fetchYtContinuationPage(
    rawToken: string,
  ): Promise<{ songs: Song[]; nextPageToken?: string }> {
    if (!this.innertube) return { songs: [] };
    const page = await this.innertube.actions.execute("/browse", {
      continuation: rawToken,
      parse: true,
    });
    const { items, nextPageToken } = extractYtPlaylistContinuation(page);
    return {
      songs: extractYtPlaylistSongs(items),
      nextPageToken,
    };
  }

  private async fetchPlaylistPage(
    playlistId: string,
    pageToken?: string,
  ): Promise<{ songs: Song[]; nextPageToken?: string }> {
    if (!this.innertube) return { songs: [] };
    if (pageToken) {
      const decoded = decodePageToken(pageToken);
      if (!decoded) return { songs: [] };
      return decoded.kind === "ytm"
        ? this.fetchYtmContinuationPage(decoded.token)
        : this.fetchYtContinuationPage(decoded.token);
    }
    try {
      const musicPlaylist = await this.innertube.music.getPlaylist(playlistId);
      return {
        songs: extractMusicPlaylistSongs(musicPlaylist.items),
        nextPageToken: extractMusicPlaylistNextToken(musicPlaylist),
      };
    } catch {
      try {
        const ytPlaylist = await this.innertube.getPlaylist(playlistId);
        return {
          songs: extractYtPlaylistSongs(ytPlaylist.items),
          nextPageToken: extractYtPlaylistNextToken(ytPlaylist),
        };
      } catch {
        return { songs: [] };
      }
    }
  }

  private async fetchArtistSongsPage(
    artistId: string,
    pageToken?: string,
  ): Promise<{ songs: Song[]; nextPageToken?: string }> {
    if (!this.innertube) return { songs: [] };
    if (pageToken) {
      const decoded = decodePageToken(pageToken);
      if (decoded?.kind !== "ytm") return { songs: [] };
      return this.fetchYtmContinuationPage(decoded.token);
    }
    const ytArtist = await this.innertube.music.getArtist(artistId);
    try {
      const songsShelf = await ytArtist.getAllSongs();
      if (songsShelf) {
        return {
          songs: extractShelfSongs(songsShelf.contents),
          nextPageToken: extractArtistShelfNextToken(songsShelf),
        };
      }
    } catch {
      // Fall through to sections
    }
    return { songs: extractArtistSectionSongs(ytArtist.sections) };
  }

  private async fetchAlbumSongsPage(
    albumId: string,
    pageToken?: string,
  ): Promise<{ songs: Song[]; nextPageToken?: string }> {
    if (!this.innertube) return { songs: [] };
    if (pageToken) {
      const decoded = decodePageToken(pageToken);
      if (decoded?.kind !== "ytm") return { songs: [] };
      return this.fetchYtmContinuationPage(decoded.token);
    }
    const ytAlbum = await this.innertube.music.getAlbum(albumId);
    const songs: Song[] = [];
    for (const item of ytAlbum.contents) {
      const parsed = parseSong(item);
      if (parsed) songs.push(parsed);
    }
    return {
      songs,
      nextPageToken: extractAlbumNextToken(ytAlbum),
    };
  }

  private async getHomeFeedRecommendations(): Promise<Song[]> {
    if (!this.innertube) return [];
    const home = await this.innertube.music.getHomeFeed();
    const songs: Song[] = [];
    for (const sec of home.sections ?? []) {
      if (sec instanceof YTNodes.MusicCarouselShelf) {
        songs.push(...extractShelfSongs(sec.contents));
      }
    }
    return songs;
  }

  private async getExploreRecommendations(): Promise<Song[]> {
    if (!this.innertube) return [];
    const explore = await this.innertube.music.getExplore();
    const songs: Song[] = [];
    for (const sec of explore.sections) {
      songs.push(...extractShelfSongs(sec.contents));
    }
    return songs;
  }

  private async getHistoryRecommendations(
    relatedSongs: Song[],
  ): Promise<Song[]> {
    if (!this.innertube || relatedSongs.length === 0) return [];

    const seenKeys = new Set<string>();
    const seenIds = new Set<string>();
    for (const s of relatedSongs) {
      const id = extractVideoId(s.song?.id ?? "");
      if (id) seenIds.add(id);
      const key = songIdentityKey(s);
      if (key !== "|") seenKeys.add(key);
    }

    // Pick up to 4 diverse seed songs across the listen history
    const seeds: Song[] = [];
    const seenArtists = new Set<string>();
    const step = Math.max(1, Math.floor(relatedSongs.length / 4));
    for (let i = 0; i < relatedSongs.length && seeds.length < 4; i += step) {
      const candidate = relatedSongs[i];
      const artistName = (candidate.artists[0]?.artistName ?? "")
        .trim()
        .toLowerCase();
      if (!artistName || !seenArtists.has(artistName)) {
        seeds.push(candidate);
        if (artistName) seenArtists.add(artistName);
      }
    }
    for (const candidate of relatedSongs) {
      if (seeds.length >= 4) break;
      if (!seeds.includes(candidate)) {
        seeds.push(candidate);
      }
    }

    const seedVideoIds = await Promise.all(
      seeds.map(async (seed): Promise<string | undefined> => {
        if (!this.innertube) return undefined;
        if (isYoutubeSong(seed)) {
          const rawId =
            seed.song?.id ?? seed.song?.playbackUrl?.url ?? seed.song?.url ?? "";
          const vid = extractVideoId(rawId);
          if (vid) return vid;
        }
        const title = seed.song?.title ?? "";
        const artists = seed.artists
          .map((a) => a.artistName ?? "")
          .filter(Boolean)
          .join(" ");
        const query = `${artists} ${title}`.trim();
        if (!query) return undefined;
        try {
          const searchRes = await this.innertube.music.search(query, {
            type: "song",
          });
          const match = searchRes.songs?.contents
            .map(parseSong)
            .find((s) => Boolean(s?.song?.id));
          return match?.song?.id ? extractVideoId(match.song.id) : undefined;
        } catch {
          return undefined;
        }
      }),
    );

    const uniqueSeeds = Array.from(
      new Set(seedVideoIds.filter((id): id is string => Boolean(id))),
    );
    if (uniqueSeeds.length === 0) return [];

    const perSeedLists = await Promise.all(
      uniqueSeeds.map(async (videoId): Promise<Song[]> => {
        if (!this.innertube) return [];
        const collected: Song[] = [];
        try {
          const panel = await this.innertube.music.getUpNext(videoId, true);
          for (const item of panel.contents) {
            if (item instanceof YTNodes.PlaylistPanelVideo) {
              const parsed = parseSong(item);
              if (parsed) collected.push(parsed);
            }
          }
        } catch (err) {
          console.warn(`music.getUpNext failed for ${videoId}`, err);
        }

        if (collected.length < 8) {
          try {
            const related = await this.innertube.music.getRelated(videoId);
            if (related instanceof YTNodes.SectionList && Array.isArray(related.contents)) {
              for (const sec of related.contents) {
                if (
                  sec instanceof YTNodes.MusicCarouselShelf ||
                  sec instanceof YTNodes.MusicShelf
                ) {
                  collected.push(...extractShelfSongs(sec.contents));
                }
              }
            }
          } catch {
            // Optional secondary source
          }
        }
        return collected;
      }),
    );

    // Interleave across seeds, filtering out songs already in listen history
    const result: Song[] = [];
    const maxLen = Math.max(...perSeedLists.map((l) => l.length), 0);
    for (let idx = 0; idx < maxLen && result.length < 30; idx++) {
      for (const list of perSeedLists) {
        if (idx >= list.length || result.length >= 30) continue;
        const candidate = list[idx];
        const vid = extractVideoId(candidate.song?.id ?? "");
        const key = songIdentityKey(candidate);
        if ((vid && seenIds.has(vid)) || (key !== "|" && seenKeys.has(key))) {
          continue;
        }
        if (vid) seenIds.add(vid);
        if (key !== "|") seenKeys.add(key);
        result.push(candidate);
      }
    }

    return result;
  }

  private async fetchUserPlaylists(): Promise<Playlist[]> {
    if (!this.innertube) return [];
    const playlists: Playlist[] = [];
    const seenIds = new Set<string>();
    const addPlaylist = (p?: Playlist) => {
      if (p?.playlistId && !seenIds.has(p.playlistId)) {
        seenIds.add(p.playlistId);
        playlists.push(p);
      }
    };

    try {
      const feed = await this.innertube.getPlaylists();
      for (const item of feed.playlists) {
        addPlaylist(parsePlaylist(item));
      }
    } catch (primaryError) {
      console.warn(
        "getPlaylists failed, falling back to YouTube Music library",
        primaryError,
      );
    }

    if (playlists.length > 0) {
      return playlists;
    }

    for (const browseId of [
      "FEmusic_liked_playlists",
      "FEplaylist_aggregation",
    ]) {
      try {
        const tvResp = await this.innertube.actions.execute("/browse", {
          browseId,
          client: "TV",
        });
        const tvPlaylists: Playlist[] = [];
        extractTvBrowsePlaylists(tvResp.data, tvPlaylists);
        for (const playlist of tvPlaylists) {
          addPlaylist(playlist);
        }
        if (playlists.length > 0) {
          return playlists;
        }
      } catch (tvErr) {
        console.warn(`TV browse ${browseId} failed`, tvErr);
      }
    }

    try {
      const likedPlaylistsResp = await this.innertube.actions.execute(
        "/browse",
        {
          browseId: "FEmusic_liked_playlists",
          client: "YTMUSIC",
          parse: true,
        },
      );
      const grids = likedPlaylistsResp.contents_memo?.getType(
        YTNodes.Grid,
        YTNodes.MusicShelf,
      );
      if (grids) {
        for (const item of extractLibraryItems(grids)) {
          addPlaylist(parseLibraryPlaylistItem(item));
        }
      }
    } catch (err) {
      console.warn("FEmusic_liked_playlists browse failed", err);
    }

    if (playlists.length > 0) {
      return playlists;
    }

    try {
      let library = await this.innertube.music.getLibrary();
      if (library.filters.includes("Playlists")) {
        library = await library.applyFilter("Playlists");
      }
      if (library.contents) {
        for (const item of extractLibraryItems(library.contents)) {
          addPlaylist(parseLibraryPlaylistItem(item));
        }
      }
      let pageCount = 0;
      if (library.has_continuation && pageCount < 5) {
        let cont = await library.getContinuation();
        while (pageCount < 5) {
          pageCount += 1;
          if (cont.contents) {
            const sections = Array.isArray(cont.contents)
              ? cont.contents
              : [cont.contents];
            for (const item of extractLibraryItems(sections)) {
              addPlaylist(parseLibraryPlaylistItem(item));
            }
          }
          if (!cont.has_continuation) break;
          cont = await cont.getContinuation();
        }
      }
    } catch (libErr) {
      console.error("music.getLibrary failed", libErr);
    }

    return playlists;
  }

  private async extractAudioHlsUrl(masterUrl: string): Promise<string> {
    if (!this.innertubeFetch) {
      return masterUrl;
    }
    try {
      const response = await this.innertubeFetch(masterUrl);
      if (!response.ok) {
        return masterUrl;
      }
      const body = await response.text();
      let bestAudioUrl: string | undefined;
      for (const line of body.split(/\r?\n/)) {
        if (!line.startsWith("#EXT-X-MEDIA:") || !line.includes("TYPE=AUDIO")) {
          continue;
        }
        const match = /URI="([^"]+)"/.exec(line);
        if (match?.[1]) {
          bestAudioUrl = match[1];
        }
      }
      return bestAudioUrl ?? masterUrl;
    } catch (err) {
      console.warn("Failed to extract audio-only HLS playlist", err);
      return masterUrl;
    }
  }

  private async resolveStreamUrl(
    streamingData: PlaybackStreamCandidate | undefined,
    client: StreamClient,
  ): Promise<string | undefined> {
    if (streamingData?.hlsManifestUrl) {
      return this.extractAudioHlsUrl(streamingData.hlsManifestUrl);
    }

    const candidates = collectAudioFormats(streamingData, client);
    for (const format of candidates) {
      if (format.url && !format.signatureCipher && !format.cipher) {
        if (client !== "WEB") {
          return format.url;
        }
        const player = await this.ensurePlayer();
        if (player) {
          try {
            return await player.decipher(format.url);
          } catch {
            return format.url;
          }
        }
        return format.url;
      }

      if (format.signatureCipher || format.cipher) {
        const player = await this.ensurePlayer();
        if (player) {
          try {
            return await player.decipher(
              format.url,
              format.signatureCipher,
              format.cipher,
            );
          } catch (err) {
            console.warn(`Failed to decipher format on ${client}`, err);
          }
        }
      }
    }

    return undefined;
  }

  private async waitForStreamReady(streamUrl: string): Promise<boolean> {
    if (!this.innertube) return false;
    const maxAttempts = 10;
    for (let attempt = 1; attempt <= maxAttempts; attempt += 1) {
      try {
        const res = await this.innertube.session.http.fetch_function(
          streamUrl,
          {
            method: "GET",
            headers: {
              Range: "bytes=0-0",
              "User-Agent": "Mozilla/5.0 (Windows NT 10.0; Win64; x64)",
            },
          },
        );
        if (res.status === 200 || res.status === 206) {
          return true;
        }
        if (res.status !== 403) {
          console.warn(
            `TV stream probe attempt ${attempt} returned status ${res.status}`,
          );
          return false;
        }
      } catch (err) {
        console.warn(`TV stream probe attempt ${attempt} failed`, err);
      }
    }
    return false;
  }

  private async ensureRealVisitorData(): Promise<boolean> {
    if (this.hasRealVisitorData || !this.baseFetch || !this.innertube) {
      return false;
    }
    this.hasRealVisitorData = true;
    try {
      const response = await this.baseFetch(
        "https://www.youtube.com/youtubei/v1/visitor_id?prettyPrint=false",
        {
          method: "POST",
          headers: {
            "Content-Type": "application/json",
            "User-Agent": "Mozilla/5.0 (Windows NT 10.0; Win64; x64)",
          },
          body: JSON.stringify({
            context: {
              client: {
                clientName: "WEB",
                clientVersion: "2.20250312.04.00",
                hl: "en",
                gl: "US",
              },
            },
          }),
        },
      );
      if (!response.ok) {
        console.warn(`visitor_id request failed with status ${response.status}`);
        return false;
      }
      const data = (await response.json()) as {
        responseContext?: { visitorData?: string };
      };
      const visitorData = data?.responseContext?.visitorData;
      if (!visitorData) {
        return false;
      }
      this.innertube.session.context.client.visitorData = visitorData;
      return true;
    } catch (err) {
      console.warn("Failed to fetch real Innertube visitorData", err);
      return false;
    }
  }

  private async executePlayer(
    videoId: string,
    client: StreamClient,
    poToken?: string,
  ) {
    return this.innertube!.actions.execute("/player", {
      videoId,
      client,
      racyCheckOk: true,
      contentCheckOk: true,
      serviceIntegrityDimensions: poToken ? { poToken } : undefined,
      playbackContext: {
        contentPlaybackContext: {
          vis: 0,
          splay: false,
          lactMilliseconds: "-1",
          signatureTimestamp:
            this.innertube?.session.player?.signature_timestamp,
        },
      },
    });
  }

  private async fetchStreamDetails(
    videoId: string,
    fallbackDuration: number,
  ): Promise<{
    streamUrl?: string;
    durationSeconds: number;
    expiresInSeconds?: number;
  }> {
    if (!this.innertube) {
      return { durationSeconds: fallbackDuration };
    }
    const clients = CLIENT_PRIORITY;
    let durationSeconds = fallbackDuration;
    let fallbackSabr:
      | {
          streamUrl: string;
          durationSeconds: number;
          expiresInSeconds?: number;
        }
      | undefined;

    for (const client of clients) {
      try {
        if (client === "TV" || client === "TV_EMBEDDED" || client === "WEB") {
          await this.ensurePlayer();
        }
        const poToken =
          client === "WEB"
            ? await this.poTokenProvider?.mint(videoId)
            : undefined;
        let response = await this.executePlayer(videoId, client, poToken);
        if (
          !response.data?.streamingData &&
          (await this.ensureRealVisitorData())
        ) {
          response = await this.executePlayer(videoId, client, poToken);
        }
        const playabilityStatus = response.data?.playabilityStatus?.status;
        if (
          playabilityStatus &&
          playabilityStatus !== "OK" &&
          !response.data?.streamingData
        ) {
          console.warn(
            `Client ${client} returned playability status ${playabilityStatus} for ${videoId}`,
          );
          continue;
        }
        const streamingData = response.data?.streamingData;
        const rawExpires = streamingData?.expiresInSeconds;
        const expiresInSeconds = rawExpires
          ? parseInt(rawExpires, 10)
          : undefined;
        const clientDuration = response.data?.videoDetails?.lengthSeconds
          ? Number(response.data.videoDetails.lengthSeconds)
          : durationSeconds;

        let streamUrl = await this.resolveStreamUrl(streamingData, client);
        if (streamUrl) {
          if (poToken && !/[?&]pot=/.test(streamUrl)) {
            const sep = streamUrl.includes("?") ? "&" : "?";
            streamUrl = `${streamUrl}${sep}pot=${encodeURIComponent(poToken)}`;
          }
          if (client === "TV") {
            const ready = await this.waitForStreamReady(streamUrl);
            if (!ready) {
              console.warn(
                `TV stream remained 403 after probe retries for ${videoId}`,
              );
              continue;
            }
          }
          return {
            streamUrl,
            durationSeconds: clientDuration,
            expiresInSeconds,
          };
        }

        const visitorData = this.innertube.session.context.client.visitorData;
        const sabrPoToken =
          (client === "WEB" && visitorData
            ? await this.poTokenProvider?.mint(visitorData)
            : undefined) ??
          poToken ??
          this.innertube.session.po_token;
        const rawSabrUrl = getString(
          getRecord(response.data, "streamingData"),
          "serverAbrStreamingUrl",
        );
        let decipheredSabrUrl: string | undefined;
        if (rawSabrUrl && client === "WEB") {
          const player = await this.ensurePlayer();
          if (player) {
            try {
              decipheredSabrUrl = await player.decipher(rawSabrUrl);
            } catch (err) {
              console.warn(`Failed to decipher SABR URL on ${client}`, err);
            }
          }
        }
        const sabrUrl = buildSabrStreamUrl(
          response.data,
          client,
          sabrPoToken,
          decipheredSabrUrl,
        );
        if (sabrUrl) {
          console.info(
            `[youtube_js][SABR] Built SABR fallback URL for ${videoId} using client ${client} (has_po_token=${Boolean(sabrPoToken)})`,
          );
          const candidate = {
            streamUrl: sabrUrl,
            durationSeconds: clientDuration,
            expiresInSeconds,
          };
          if (client === "WEB") {
            return candidate;
          }
          if (!fallbackSabr) {
            fallbackSabr = candidate;
          }
        }
      } catch (err) {
        console.error(`Failed to fetch player data with client ${client}`, err);
      }
    }
    return fallbackSabr ?? { durationSeconds };
  }

  private currentDeviceCode?: {
    device_code: string;
    user_code: string;
    verification_url: string;
    interval: number;
  };

  private register_api() {
    api.on("performAccountLogin", async ({ loginStatus }) => {
      await this.ensureReady();
      if (!this.innertube) {
        return new PerformAccountLoginResponse();
      }

      if (loginStatus) {
        try {
          this.innertube.session.oauth.client_id ??=
            await this.innertube.session.oauth.getClientID();
          const deviceCode =
            await this.innertube.session.oauth.getDeviceAndUserCode();
          this.currentDeviceCode = deviceCode;
          return new PerformAccountLoginResponse({
            url: deviceCode.verification_url ?? "",
            deviceCode: deviceCode.user_code,
          });
        } catch (e) {
          console.error("failed to start oauth flow", e);
          return new PerformAccountLoginResponse();
        }
      }

      this.currentDeviceCode = undefined;
      try {
        await this.innertube.session.signOut();
        await api.deleteSecure("youtube_oauth_tokens");
        await this.save_cached_username(undefined);
      } catch (e) {
        console.error("failed to signOut", e);
      }
      await this.sync_account(false);
      return new PerformAccountLoginResponse();
    });

    api.on("oauthCallback", async ({ callbackUri }) => {
      await this.ensureReady();
      if (!this.innertube) {
        return new OauthCallbackResponse();
      }

      const client = this.innertube.session.oauth.client_id ?? await this.innertube.session.oauth.getClientID();
      const deviceCode = this.currentDeviceCode?.device_code ?? callbackUri;

      if (client && deviceCode) {
        try {
          const res = await this.innertube.session.http.fetch_function(
            this.innertube.session.oauth.AUTH_SERVER_TOKEN_URL,
            {
              method: "POST",
              headers: { "Content-Type": "application/json" },
              body: JSON.stringify({
                client_id: client.client_id,
                client_secret: client.client_secret,
                code: deviceCode,
                grant_type: "http://oauth.net/grant_type/device/1.0", // NOSONAR
              }),
            },
          );
          const text = await res.text();
          const data: {
            access_token?: string;
            refresh_token?: string;
            expiry_date?: string;
            expires_in?: number;
            token_type?: string;
            scope?: string;
            error?: string;
          } = JSON.parse(text);

          if (data.access_token && data.refresh_token) {
            const tokens: OAuth2Tokens = {
              access_token: data.access_token,
              refresh_token: data.refresh_token,
              expiry_date:
                data.expiry_date ??
                new Date(
                  Date.now() + (data.expires_in ?? 3600) * 1000,
                ).toISOString(),
              token_type: data.token_type,
              scope: data.scope,
              client,
            };
            await this.innertube.session.signIn(tokens);
            await this.save_tokens(tokens);
          }
        } catch (e) {
          console.error("failed to exchange token in oauthCallback", e);
        }
      }

      await this.sync_account();
      return new OauthCallbackResponse();
    });

    api.on("requestedPlaylistSongs", async ({ id, pageToken, refresh }) => {
      await this.ensureReady();
      if (!this.innertube || !id) {
        return new RequestedPlaylistSongsResponse();
      }
      const playlistId = extractPlaylistId(id);
      const normalizedToken = pageToken?.trim() || undefined;
      const cacheKey = playlistSongsCacheKey(playlistId, normalizedToken);
      if (!refresh) {
        const cached = await api.getCache(
          cacheKey,
          RequestedPlaylistSongsResponse,
        );
        if (cached) {
          return cached;
        }
      }
      try {
        const { songs, nextPageToken } = await this.fetchPlaylistPage(
          playlistId,
          normalizedToken,
        );
        const resp = new RequestedPlaylistSongsResponse({
          songs,
          nextPageToken,
        });
        if (songs.length > 0) {
          await api.setCache(cacheKey, resp, CACHE_TTL_SECONDS);
        }
        return resp;
      } catch (error_) {
        console.error("failed to get playlist songs", error_);
        return new RequestedPlaylistSongsResponse();
      }
    });

    api.on("requestedArtistSongs", async ({ artist, pageToken }) => {
      await this.ensureReady();
      if (!this.innertube || !artist?.artistId) {
        return new RequestedArtistSongsResponse();
      }
      const artistId = sanitizeId(artist.artistId);
      const normalizedToken = pageToken?.trim() || undefined;
      const cacheKey = artistSongsCacheKey(artistId, normalizedToken);
      const cached = await api.getCache(cacheKey, RequestedArtistSongsResponse);
      if (cached) {
        return cached;
      }
      try {
        const { songs, nextPageToken } = await this.fetchArtistSongsPage(
          artistId,
          normalizedToken,
        );
        const resp = new RequestedArtistSongsResponse({
          songs,
          nextPageToken,
        });
        if (songs.length > 0) {
          await api.setCache(cacheKey, resp, CACHE_TTL_SECONDS);
        }
        return resp;
      } catch (error_) {
        console.error("failed to get artist songs", error_);
        return new RequestedArtistSongsResponse();
      }
    });

    api.on("requestedAlbumSongs", async ({ album, pageToken }) => {
      await this.ensureReady();
      if (!this.innertube || !album?.albumId) {
        return new RequestedAlbumSongsResponse();
      }
      const albumId = sanitizeId(album.albumId);
      const normalizedToken = pageToken?.trim() || undefined;
      const cacheKey = albumSongsCacheKey(albumId, normalizedToken);
      const cached = await api.getCache(cacheKey, RequestedAlbumSongsResponse);
      if (cached) {
        return cached;
      }
      try {
        const { songs, nextPageToken } = await this.fetchAlbumSongsPage(
          albumId,
          normalizedToken,
        );
        const resp = new RequestedAlbumSongsResponse({ songs, nextPageToken });
        if (songs.length > 0) {
          await api.setCache(cacheKey, resp, CACHE_TTL_SECONDS);
        }
        return resp;
      } catch (error_) {
        console.error("failed to get album songs", error_);
        return new RequestedAlbumSongsResponse();
      }
    });

    api.on("requestedRecommendations", async ({ refresh, relatedSongs }) => {
      await this.ensureReady();
      if (!this.innertube) {
        return new RequestedRecommendationsResponse();
      }
      const loggedIn = this.innertube.session.logged_in;
      const authStatus = loggedIn ? "auth" : "anon";
      const hasHistory = Boolean(relatedSongs && relatedSongs.length > 0);
      const cacheKey = hasHistory
        ? recommendationsCacheKey(
            authStatus,
            buildHistoryFingerprint(relatedSongs),
          )
        : recommendationsCacheKey(authStatus);
      if (!refresh) {
        const cached = await api.getCache(
          cacheKey,
          RequestedRecommendationsResponse,
        );
        if (cached) {
          return cached;
        }
      }
      try {
        let songs = hasHistory
          ? await this.getHistoryRecommendations(relatedSongs)
          : [];
        if (songs.length === 0) {
          songs = loggedIn
            ? await this.getHomeFeedRecommendations()
            : await this.getExploreRecommendations();
        }
        const resp = new RequestedRecommendationsResponse({ songs });
        if (songs.length > 0) {
          await api.setCache(cacheKey, resp, CACHE_TTL_SECONDS);
        }
        return resp;
      } catch (error_) {
        console.error("failed to get recommendations", error_);
        return new RequestedRecommendationsResponse();
      }
    });

    api.on("requestedPlaylists", async ({ refresh }) => {
      await this.ensureReady();
      if (!this.innertube?.session.logged_in) {
        return new RequestedPlaylistsResponse();
      }
      const cacheKey = userPlaylistsCacheKey();
      if (!refresh) {
        const cached = await api.getCache(
          cacheKey,
          RequestedPlaylistsResponse,
        );
        if (cached) {
          return cached;
        }
      }
      try {
        const playlists = await this.fetchUserPlaylists();
        const resp = new RequestedPlaylistsResponse({ playlists });
        if (playlists.length > 0) {
          await api.setCache(cacheKey, resp, CACHE_TTL_SECONDS);
        }
        return resp;
      } catch (error_) {
        console.error("failed to get playlists", error_);
        return new RequestedPlaylistsResponse();
      }
    });

    api.on("requestedSearchResult", async ({ query }) => {
      const classification = classifyQuery(query);
      if (
        classification.kind === "foreign_url" ||
        classification.kind === "unsupported_youtube_url"
      ) {
        return new RequestedSearchResultResponse();
      }

      await this.ensureReady();
      if (!this.innertube) {
        return new RequestedSearchResultResponse();
      }
      const cacheKey = searchCacheKey(query);
      const cached = await api.getCache(cacheKey, RequestedSearchResultResponse);
      if (cached) {
        return cached;
      }

      if (classification.kind === "youtube") {
        const resp = await this.resolveUrlSearch(classification.target);
        if (
          resp.songs.length > 0 ||
          resp.albums.length > 0 ||
          resp.artists.length > 0 ||
          resp.playlists.length > 0
        ) {
          await api.setCache(cacheKey, resp, CACHE_TTL_SECONDS);
        }
        return resp;
      }

      const songSearchRes = await this.innertube.music.search(query, {
        type: "song",
      });
      const playlistSearchRes = await this.innertube.music.search(query, {
        type: "playlist",
      });
      const artistSearchRes = await this.innertube.music.search(query, {
        type: "artist",
      });
      const albumSearchRes = await this.innertube.music.search(query, {
        type: "album",
      });

      if ((songSearchRes.songs?.contents.length ?? 0) < 10) {
        const searchRes2 = await songSearchRes.getMore(songSearchRes.songs);
        songSearchRes.albums?.contents.push(...(searchRes2.albums?.contents ?? []));
        songSearchRes.songs?.contents.push(...(searchRes2.songs?.contents ?? []));
        songSearchRes.artists?.contents.push(...(searchRes2.artists?.contents ?? []));
        songSearchRes.playlists?.contents.push(
          ...(searchRes2.playlists?.contents ?? []),
        );
      }

      const resp = new RequestedSearchResultResponse({
        songs: songSearchRes.songs?.contents.map(parseSong).filter(Boolean),
        playlists: playlistSearchRes.playlists?.contents
          .map(parsePlaylist)
          .filter(Boolean),
        artists: artistSearchRes.artists?.contents
          .map(parseArtist)
          .filter(Boolean),
        albums: albumSearchRes.albums?.contents.map(parseAlbum).filter(Boolean),
      });
      await api.setCache(cacheKey, resp, CACHE_TTL_SECONDS);
      return resp;
    });

    api.on("playbackDetailsRequested", async ({ song }) => {
      if (!song) {
        return new PlaybackDetailsRequestedResponse();
      }

      const rawId =
        song.song?.id ?? song.song?.playbackUrl?.url ?? song.song?.url ?? "";
      const ownVideoId = isYoutubeSong(song) ? extractVideoId(rawId) : "";
      const fallbackQuery = ownVideoId
        ? ""
        : `${song.artists
            .map((a) => a.artistName ?? "")
            .filter(Boolean)
            .join(" ")} ${song.song?.title ?? ""}`.trim();
      const online = await this.isOnline();

      if (!online) {
        const offline = await this.loadOfflinePlayback(ownVideoId, fallbackQuery);
        return offline ?? new PlaybackDetailsRequestedResponse();
      }

      let videoId = ownVideoId;
      if (!videoId) {
        if (!fallbackQuery) {
          return new PlaybackDetailsRequestedResponse();
        }
        await this.ensureReady();
        if (!this.innertube) {
          const offline = await this.loadOfflinePlayback("", fallbackQuery);
          return offline ?? new PlaybackDetailsRequestedResponse();
        }
        try {
          const searchRes = await this.innertube.music.search(fallbackQuery, {
            type: "song",
          });
          const firstSong = searchRes.songs?.contents
            .map(parseSong)
            .find((s) => Boolean(s?.song?.id));
          videoId = extractVideoId(firstSong?.song?.id ?? "");
        } catch (error_) {
          console.error(`Fallback search failed for ${fallbackQuery}`, error_);
          const offline = await this.loadOfflinePlayback("", fallbackQuery);
          return offline ?? new PlaybackDetailsRequestedResponse();
        }
      }
      if (!videoId) {
        const offline = await this.loadOfflinePlayback("", fallbackQuery);
        return offline ?? new PlaybackDetailsRequestedResponse();
      }

      const cacheKey = playbackCacheKey(videoId);
      const cached = await api.getCache(cacheKey, PlaybackDetailsRequestedResponse);
      if (cached) {
        return cached;
      }

      await this.ensureReady();
      if (!this.innertube) {
        const offline = await this.loadOfflinePlayback(videoId, fallbackQuery);
        return offline ?? new PlaybackDetailsRequestedResponse();
      }

      const fallbackDuration = song.song?.duration?.seconds
        ? Number(song.song.duration.seconds)
        : 0;

      let streamUrl = "";
      let durationSeconds = 0;
      let expiresInSeconds: number | undefined;
      try {
        const details = await this.fetchStreamDetails(videoId, fallbackDuration);
        streamUrl = details.streamUrl;
        durationSeconds = details.durationSeconds;
        expiresInSeconds = details.expiresInSeconds;
      } catch (error_) {
        console.error(`Failed to resolve stream for video: ${videoId}`, error_);
        const offline = await this.loadOfflinePlayback(videoId, fallbackQuery);
        return offline ?? new PlaybackDetailsRequestedResponse();
      }

      if (!streamUrl) {
        console.error(`No playback stream available for video: ${videoId}`);
        const offline = await this.loadOfflinePlayback(videoId, fallbackQuery);
        return offline ?? new PlaybackDetailsRequestedResponse();
      }
      console.info(
        `[youtube_js][playback] Resolved ${videoId} via ${streamUrl.startsWith("sabr://") ? "SABR" : "direct/HLS"}`,
      );

      const ttlSeconds =
        expiresInSeconds && expiresInSeconds > 0 ? expiresInSeconds : 20 * 60;
      const expiresAtSeconds = Math.floor(Date.now() / 1000) + ttlSeconds;

      const resp = new PlaybackDetailsRequestedResponse({
        url: streamUrl,
        cacheKey: `youtube:${videoId}`,
        duration:
          durationSeconds > 0
            ? new Duration({
                seconds: BigInt(Math.floor(durationSeconds)),
              })
            : undefined,
        expiresAt: new Timestamp({
          seconds: BigInt(expiresAtSeconds),
        }),
      });

      if (expiresInSeconds && expiresInSeconds > 60) {
        await api.setCache(cacheKey, resp, expiresInSeconds - 60);
      }
      await this.saveOfflinePlayback(videoId, resp, fallbackQuery);

      return resp;
    });
  }
}

export function entry(): number {
  extension = new YoutubeJsExtension();
  extension.init();
  console.log("started youtubejs extension successfully");
  return 0;
}
