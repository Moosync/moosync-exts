import {
  Artist,
  ExtensionAccountDetail,
  OauthCallbackResponse,
  OpenExternalUrlRequest,
  PerformAccountLoginResponse,
  PlaybackDetailsRequestedResponse,
  Playlist,
  RegisterOauthRequest,
  RequestedAlbumSongsResponse,
  RequestedArtistSongsResponse,
  RequestedPlaylistSongsResponse,
  RequestedPlaylistsResponse,
  RequestedRecommendationsResponse,
  RequestedSearchResultResponse,
  SetAccountRequest,
  Song,
  Timestamp,
  getApi,
  secondsToProto,
} from "wasm-extension-js";
import {
  extractPlaylistId,
  extractVideoId,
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
  RECOMMENDATIONS_EXPLORE_TTL_SECONDS,
  RECOMMENDATIONS_HISTORY_TTL_SECONDS,
  albumSongsCacheKey,
  artistSongsCacheKey,
  fallbackMatchCacheKey,
  playbackCacheKey,
  playbackOfflineCacheKey,
  playlistSongsCacheKey,
  recommendationsExploreCacheKey,
  recommendationsHistoryCacheKey,
  searchCacheKey,
  userPlaylistsCacheKey,
} from "./cache_keys";
import {
  MAX_ANALYTICS_SEEDS,
  RecommendationCollector,
  buildAnalyticsSeeds,
  interleaveSongs,
  resolveRecommendationLimit,
  sampleDiverseSeeds,
} from "./recommendations";
import {
  buildHistoryFingerprint,
  extractArtistSectionSongs,
  extractLibraryItems,
  extractMusicPlaylistSongs,
  extractShelfSongs,
  extractTvBrowsePlaylists,
  extractYtPlaylistSongs,
  getArray,
  getRecord,
  getString,
  isRecord,
  isYoutubeSong,
  parseLibraryPlaylistItem,
} from "./parsers";
import {
  CLIENT_PRIORITY,
  PlaybackStreamCandidate,
  PlaybackStreamFormat,
  StreamClient,
  buildSabrStreamUrl,
  collectAudioFormats,
} from "./streaming";
import { PoTokenProvider } from "./po_token";

export { handle_extension_command } from "wasm-extension-js";
import { Innertube, OAuth2Tokens, Platform, Player, YTNodes } from "youtubei.js";

type Format = Awaited<ReturnType<Innertube["getStreamingData"]>>;

let extension: YoutubeJsExtension;
const api = getApi();
const CACHE_TTL_SECONDS = 3600;

class YoutubeJsExtension {
  private innertube?: Innertube;
  private initPromise?: Promise<void>;
  private playerPromise?: Promise<Player | undefined>;
  private cachedUsername?: string;
  private poTokenProvider?: PoTokenProvider;
  private innertubeFetch?: typeof Platform.shim.fetch;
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
    if (Reflect.get(globalThis, "Intl") === undefined) {
      Reflect.set(globalThis, "Intl", {
        DateTimeFormat: () => ({
          resolvedOptions: () => ({ timeZone: "UTC" }),
        }),
      });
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
      this.innertubeFetch = fetchWithAuthFallback;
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
        if (!(await api.isOnline())) {
          await this.sync_account(Boolean(this.cachedUsername));
          return;
        }
        try {
          await this.innertube.session.signIn(tokens);
          await this.sync_account(Boolean(this.cachedUsername));
          return;
        } catch (error_) {
          console.error("failed to signIn with stored tokens", error_);
          if (!(await api.isOnline())) {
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
    await api.setCache(playbackOfflineCacheKey(videoId), offlineResp);
    if (fallbackQuery) {
      await api.setCache(fallbackMatchCacheKey(fallbackQuery), offlineResp);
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

  /** Parses OAuth tokens from either structured secure storage or legacy JSON strings. */
  private parseStoredTokens(raw: unknown): OAuth2Tokens | undefined {
    let candidate: unknown = raw;
    if (typeof raw === "string") {
      try {
        candidate = JSON.parse(raw);
      } catch (err) {
        console.warn("Failed to parse stored YouTube OAuth tokens", err);
        return undefined;
      }
    }
    if (!isRecord(candidate)) {
      return undefined;
    }
    const accessToken = getString(candidate, "access_token");
    const refreshToken = getString(candidate, "refresh_token");
    const expiryDate = getString(candidate, "expiry_date");
    if (!accessToken || !refreshToken || !expiryDate) {
      return undefined;
    }
    const clientRec = getRecord(candidate, "client");
    const clientId = getString(clientRec, "client_id");
    const clientSecret = getString(clientRec, "client_secret");
    return {
      access_token: accessToken,
      refresh_token: refreshToken,
      expiry_date: expiryDate,
      token_type: getString(candidate, "token_type"),
      scope: getString(candidate, "scope"),
      client:
        clientId && clientSecret
          ? { client_id: clientId, client_secret: clientSecret }
          : undefined,
    };
  }

  private async save_tokens(tokens: OAuth2Tokens): Promise<void> {
    await api.setSecure("youtube_oauth_tokens", tokens);
  }

  private async load_tokens(): Promise<OAuth2Tokens | undefined> {
    const raw = await api.getSecure<unknown>("youtube_oauth_tokens");
    return this.parseStoredTokens(raw);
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

  /** Extracts song cards from the logged-in YouTube Music Home Feed. */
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

  /** Extracts song cards from the YouTube Music Explore shelves. */
  private async getExploreRecommendations(): Promise<Song[]> {
    if (!this.innertube) return [];
    const explore = await this.innertube.music.getExplore();
    const songs: Song[] = [];
    for (const sec of explore.sections) {
      songs.push(...extractShelfSongs(sec.contents));
    }
    return songs;
  }

  /** Resolves a seed song to a YouTube video ID via native ID or song search. */
  private async resolveSeedVideoId(seed: Song): Promise<string | undefined> {
    if (!this.innertube) return undefined;
    if (isYoutubeSong(seed)) {
      const rawId =
        seed.song?.id ?? seed.song?.playbackUrl?.url ?? seed.song?.url ?? "";
      const vid = extractVideoId(rawId);
      if (vid) return vid;
    }
    const title = (seed.song?.title ?? "").trim();
    const artists = seed.artists
      .map((a) => (a.artistName ?? "").trim())
      .filter(Boolean)
      .join(" ");
    const query =
      artists && title && title.toLowerCase() !== artists.toLowerCase()
        ? `${artists} ${title}`
        : title || artists;
    if (!query) return undefined;
    try {
      const searchRes = await this.innertube.music.search(query, {
        type: "song",
      });
      const match = searchRes.songs?.contents
        .map(parseSong)
        .find((s) => Boolean(s?.song?.id));
      return match?.song?.id ? extractVideoId(match.song.id) : undefined;
    } catch (err) {
      console.warn(`music.search failed while resolving seed '${query}'`, err);
      return undefined;
    }
  }

  /** Fetches up-next and related shelf songs for a single resolved YouTube video ID. */
  private async fetchSeedRelatedSongs(videoId: string): Promise<Song[]> {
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
        if (
          related instanceof YTNodes.SectionList &&
          Array.isArray(related.contents)
        ) {
          for (const sec of related.contents) {
            if (
              sec instanceof YTNodes.MusicCarouselShelf ||
              sec instanceof YTNodes.MusicShelf
            ) {
              collected.push(...extractShelfSongs(sec.contents));
            }
          }
        }
      } catch (err) {
        console.warn(`music.getRelated failed for ${videoId}`, err);
      }
    }
    return collected;
  }

  /** Generates deduplicated up-next/related recommendations from seed songs. */
  private async getHistoryRecommendations(
    seedSongs: Song[],
    excludeSongIds: string[],
    excludeTitlesArtists: string[],
    limit: number,
  ): Promise<Song[]> {
    if (!this.innertube || seedSongs.length === 0) return [];

    const collector = new RecommendationCollector(
      seedSongs,
      excludeSongIds,
      excludeTitlesArtists,
      limit,
    );
    const seeds = sampleDiverseSeeds(seedSongs, MAX_ANALYTICS_SEEDS);
    const seedVideoIds = await Promise.all(
      seeds.map((seed) => this.resolveSeedVideoId(seed)),
    );
    const uniqueSeeds = Array.from(
      new Set(seedVideoIds.filter((id): id is string => Boolean(id))),
    );
    if (uniqueSeeds.length === 0) return [];

    const perSeedLists = await Promise.all(
      uniqueSeeds.map((videoId) => this.fetchSeedRelatedSongs(videoId)),
    );
    const maxLen = Math.max(...perSeedLists.map((l) => l.length), 0);
    for (let idx = 0; idx < maxLen && !collector.isFull(); idx += 1) {
      for (const list of perSeedLists) {
        if (idx >= list.length || collector.isFull()) continue;
        collector.pushUnique(list[idx]);
      }
    }

    return collector.intoSongs();
  }

  /** Blends analytics-seeded recommendations with Home Feed and Explore fallbacks. */
  private async getExploreBlendedRecommendations(
    loggedIn: boolean,
    excludeSongIds: string[],
    excludeTitlesArtists: string[],
    limit: number,
  ): Promise<Song[]> {
    const analyticsSeeds = await buildAnalyticsSeeds(api);
    const historySongs =
      analyticsSeeds.length > 0
        ? await this.getHistoryRecommendations(
            analyticsSeeds,
            excludeSongIds,
            excludeTitlesArtists,
            limit,
          )
        : [];
    const collector = new RecommendationCollector(
      analyticsSeeds,
      excludeSongIds,
      excludeTitlesArtists,
      limit,
    );
    if (loggedIn) {
      let homeSongs: Song[] = [];
      try {
        homeSongs = await this.getHomeFeedRecommendations();
      } catch (homeErr) {
        console.warn("music.getHomeFeed failed", homeErr);
      }
      collector.extendUnique(interleaveSongs(historySongs, homeSongs));
    } else {
      collector.extendUnique(historySongs);
    }
    if (collector.intoSongs().length < Math.min(limit, 8)) {
      try {
        const exploreSongs = await this.getExploreRecommendations();
        collector.extendUnique(exploreSongs);
      } catch (exploreErr) {
        console.warn("music.getExplore failed", exploreErr);
      }
    }
    return collector.intoSongs();
  }

  /** Handles `requestedRecommendations` with auth-scoped caching, exclusions, and fallbacks. */
  private async handleRequestedRecommendations(
    relatedSongs: Song[],
    refresh: boolean,
    excludeSongIds: string[],
    excludeTitlesArtists: string[],
    limit?: number,
  ): Promise<RequestedRecommendationsResponse> {
    await this.ensureReady();
    if (!this.innertube) {
      return new RequestedRecommendationsResponse();
    }
    const loggedIn = this.innertube.session.logged_in;
    const authStatus = loggedIn ? "auth" : "anon";
    const hasHistory = relatedSongs.length > 0;
    const effectiveLimit = resolveRecommendationLimit(limit);
    const cacheKey = hasHistory
      ? recommendationsHistoryCacheKey(
          authStatus,
          buildHistoryFingerprint(relatedSongs),
        )
      : recommendationsExploreCacheKey(authStatus);
    const ttlSeconds = hasHistory
      ? RECOMMENDATIONS_HISTORY_TTL_SECONDS
      : RECOMMENDATIONS_EXPLORE_TTL_SECONDS;
    if (!refresh) {
      const cached = await api.getCache(
        cacheKey,
        RequestedRecommendationsResponse,
      );
      if (cached) {
        const filtered = RecommendationCollector.filter(
          cached.songs,
          relatedSongs,
          excludeSongIds,
          excludeTitlesArtists,
          effectiveLimit,
        );
        if (filtered.length > 0) {
          return new RequestedRecommendationsResponse({ songs: filtered });
        }
      }
    }
    try {
      let songs: Song[] = [];
      if (hasHistory) {
        songs = await this.getHistoryRecommendations(
          relatedSongs,
          excludeSongIds,
          excludeTitlesArtists,
          effectiveLimit,
        );
        if (songs.length === 0) {
          songs = await this.fetchHistoryFallbackSongs(
            loggedIn,
            relatedSongs,
            excludeSongIds,
            excludeTitlesArtists,
            effectiveLimit,
          );
        }
      } else {
        songs = await this.getExploreBlendedRecommendations(
          loggedIn,
          excludeSongIds,
          excludeTitlesArtists,
          effectiveLimit,
        );
      }
      const resp = new RequestedRecommendationsResponse({ songs });
      if (songs.length > 0) {
        await api.setCache(cacheKey, resp, ttlSeconds);
      }
      return resp;
    } catch (error_) {
      console.error("failed to get recommendations", error_);
      return new RequestedRecommendationsResponse();
    }
  }

  /** Falls back to Home Feed (when logged in) then Explore when history expansion is empty. */
  private async fetchHistoryFallbackSongs(
    loggedIn: boolean,
    relatedSongs: Song[],
    excludeSongIds: string[],
    excludeTitlesArtists: string[],
    limit: number,
  ): Promise<Song[]> {
    let fallback: Song[] = [];
    if (loggedIn) {
      try {
        fallback = await this.getHomeFeedRecommendations();
      } catch (homeErr) {
        console.warn("music.getHomeFeed fallback failed", homeErr);
      }
    }
    if (fallback.length === 0) {
      try {
        fallback = await this.getExploreRecommendations();
      } catch (exploreErr) {
        console.warn("music.getExplore fallback failed", exploreErr);
      }
    }
    return RecommendationCollector.filter(
      fallback,
      relatedSongs,
      excludeSongIds,
      excludeTitlesArtists,
      limit,
    );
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
      const data: unknown = await response.json();
      const responseContext = getRecord(data, "responseContext");
      const visitorData = getString(responseContext, "visitorData");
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

    api.on(
      "requestedRecommendations",
      async ({
        refresh,
        relatedSongs,
        excludeSongIds,
        excludeTitlesArtists,
        limit,
      }) =>
        this.handleRequestedRecommendations(
          relatedSongs,
          refresh,
          excludeSongIds,
          excludeTitlesArtists,
          limit,
        ),
    );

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
      const online = await api.isOnline();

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
            ? secondsToProto(Math.floor(durationSeconds))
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
