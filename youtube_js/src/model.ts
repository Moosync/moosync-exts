import {
  Album,
  Artist,
  Duration,
  InnerSong,
  Playlist,
  Song,
} from "wasm-extension-js";
import Innertube, { Misc, YT, YTMusic, YTNodes } from "youtubei.js";

type AsyncReturnType<T extends (...args: any) => any> = Awaited<ReturnType<T>>;
type MusicSearchResponse = AsyncReturnType<Innertube["music"]["search"]>;
type YtPlaylist = MusicSearchResponse["playlists"]["contents"][0];
type YtAlbum = MusicSearchResponse["albums"]["contents"][0];
type YtArtist = MusicSearchResponse["artists"]["contents"][0];
type Thumbnail = MusicSearchResponse["songs"]["contents"][0]["thumbnails"][0];

export function sanitizeId(id: string): string {
  if (!id) return "";
  let clean = id.trim();
  const prefixes = [
    "extension://app.moosync.youtube_js/",
    "extension://moosync.youtube/",
    "extension://moosync.youtubedl/",
    "app.moosync.youtube.js:",
    "app.moosync.youtube_js:",
    "moosync.youtube:",
    "youtube_js:",
    "youtube-playlist:",
    "youtube-artist:",
    "youtube-album:",
    "youtube:",
  ];
  let changed = true;
  while (changed) {
    changed = false;
    for (const prefix of prefixes) {
      if (clean.startsWith(prefix)) {
        clean = clean.slice(prefix.length);
        changed = true;
        break;
      }
    }
  }
  return clean;
}

export function extractVideoId(input: string): string {
  if (!input) return "";
  const clean = sanitizeId(input);
  try {
    const url = new URL(clean);
    if (url.hostname.includes("youtu.be")) {
      const id = url.pathname.slice(1).split("/")[0].split("?")[0];
      if (id) return id;
    }
    const v = url.searchParams.get("v");
    if (v) return v;

    for (const prefix of ["/embed/", "/v/", "/shorts/", "/live/"]) {
      if (url.pathname.startsWith(prefix)) {
        const id = url.pathname.slice(prefix.length).split("/")[0].split("?")[0];
        if (id) return id;
      }
    }
    const pathParts = url.pathname.split("/").filter(Boolean);
    if (pathParts.length === 1 && /^[a-zA-Z0-9_-]{11}$/.test(pathParts[0])) {
      return pathParts[0];
    }
  } catch {
    // Not a URL
  }

  if (/^[a-zA-Z0-9_-]{11}$/.test(clean)) {
    return clean;
  }
  const match = clean.match(/([a-zA-Z0-9_-]{11})/);
  if (match) {
    return match[1];
  }

  return clean;
}

export function extractPlaylistId(input: string): string {
  const clean = sanitizeId(input);
  try {
    const url = new URL(clean);
    const list = url.searchParams.get("list");
    if (list) return list;
  } catch {
    // Not a URL, input is already an ID
  }
  return clean;
}

interface ThumbnailLike {
  url: string;
  width?: number;
  height?: number;
}

export function formatThumbnailUrl(url?: string): string | undefined {
  if (!url) return undefined;
  if (url.startsWith("//")) return `https:${url}`;
  return url;
}

function getBestThumbnail(
  thumbnails?: readonly ThumbnailLike[] | null,
): ThumbnailLike | undefined {
  if (!thumbnails || thumbnails.length === 0) return undefined;
  return thumbnails.reduce<ThumbnailLike | undefined>((best, current) => {
    if (!best) return current;
    return (current.width ?? 0) > (best.width ?? 0) ? current : best;
  }, undefined);
}

function getLowestThumbnail(
  thumbnails?: readonly ThumbnailLike[] | null,
): ThumbnailLike | undefined {
  if (!thumbnails || thumbnails.length === 0) return undefined;
  return thumbnails.reduce<ThumbnailLike | undefined>((lowest, current) => {
    if (!lowest) return current;
    return (current.width ?? 0) < (lowest.width ?? 0) ? current : lowest;
  }, undefined);
}

function resolveCoverPaths(
  id: string,
  thumbnails?: readonly ThumbnailLike[] | null,
): { high: string; low: string } {
  const best = getBestThumbnail(thumbnails);
  const low = getLowestThumbnail(thumbnails) ?? best;
  const highUrl =
    formatThumbnailUrl(best?.url) ?? `https://i.ytimg.com/vi/${id}/hqdefault.jpg`;
  const lowUrl =
    formatThumbnailUrl(low?.url) ?? `https://i.ytimg.com/vi/${id}/mqdefault.jpg`;
  return { high: highUrl, low: lowUrl };
}

export function parseSong(
  input:
    | YTMusic.TrackInfo
    | YT.VideoInfo
    | YTNodes.MusicResponsiveListItem
    | YTNodes.MusicTwoRowItem
    | YTNodes.PlaylistVideo
    | YTNodes.PlaylistPanelVideo
    | undefined
    | null,
): Song | undefined {
  if (!input) return undefined;

  if (input instanceof YTMusic.TrackInfo || input instanceof YT.VideoInfo) {
    const info = input.basic_info;
    const id = info?.id;
    if (!id) return undefined;

    const artist = parseArtist(info);
    const covers = resolveCoverPaths(id, info.thumbnail);
    return new Song({
      artists: artist ? [artist] : [],
      song: new InnerSong({
        id: `youtube:${id}`,
        title: info.title,
        url: `https://www.youtube.com/watch?v=${id}`,
        duration: new Duration({
          seconds: BigInt(Math.floor(info.duration ?? 0)),
        }),
        songCoverPathHigh: covers.high,
        songCoverPathLow: covers.low,
      }),
    });
  }

  if (input instanceof YTNodes.PlaylistVideo) {
    if (!input.id) return undefined;
    const artist = parseArtist(input.author);
    const covers = resolveCoverPaths(input.id, input.thumbnails);
    return new Song({
      artists: artist ? [artist] : [],
      song: new InnerSong({
        id: `youtube:${input.id}`,
        title: input.title?.text,
        url: `https://www.youtube.com/watch?v=${input.id}`,
        duration: new Duration({
          seconds: BigInt(Math.floor(input.duration?.seconds ?? 0)),
        }),
        songCoverPathHigh: covers.high,
        songCoverPathLow: covers.low,
      }),
    });
  }

  if (input instanceof YTNodes.MusicResponsiveListItem) {
    if (!input.id) return undefined;
    const album = parseAlbum(input.album);
    const thumbs = input.thumbnails?.length
      ? input.thumbnails
      : input.thumbnail?.contents;
    const covers = resolveCoverPaths(input.id, thumbs);
    return new Song({
      album,
      artists: input.artists?.map((a) => parseArtist(a)).filter(Boolean),
      song: new InnerSong({
        id: `youtube:${input.id}`,
        title: input.title ?? input.name,
        url:
          input.endpoint?.toURL() ?? `https://www.youtube.com/watch?v=${input.id}`,
        year: input.year,
        duration: new Duration({
          seconds: BigInt(Math.floor(input.duration?.seconds ?? 0)),
        }),
        songCoverPathHigh: covers.high,
        songCoverPathLow: covers.low,
      }),
    });
  }

  if (input instanceof YTNodes.MusicTwoRowItem) {
    if (!input.id) return undefined;
    const covers = resolveCoverPaths(input.id, input.thumbnail);
    return new Song({
      artists: input.artists?.map((a) => parseArtist(a)).filter(Boolean),
      song: new InnerSong({
        id: `youtube:${input.id}`,
        title: input.title?.text,
        url:
          input.endpoint?.toURL() ?? `https://www.youtube.com/watch?v=${input.id}`,
        year: input.year,
        songCoverPathHigh: covers.high,
        songCoverPathLow: covers.low,
      }),
    });
  }

  if (input instanceof YTNodes.PlaylistPanelVideo) {
    if (!input.video_id) return undefined;
    const covers = resolveCoverPaths(input.video_id, input.thumbnail);
    const artists = input.artists?.length
      ? input.artists.map((a) => parseArtist(a)).filter(Boolean)
      : input.author
        ? [new Artist({ artistName: input.author })]
        : [];
    return new Song({
      album: input.album ? parseAlbum(input.album) : undefined,
      artists,
      song: new InnerSong({
        id: `youtube:${input.video_id}`,
        title: input.title?.text,
        url:
          input.endpoint?.toURL() ??
          `https://www.youtube.com/watch?v=${input.video_id}`,
        duration: new Duration({
          seconds: BigInt(Math.floor(input.duration?.seconds ?? 0)),
        }),
        songCoverPathHigh: covers.high,
        songCoverPathLow: covers.low,
      }),
    });
  }

  return undefined;
}

export function normalizePlaylistId(rawId: string): string {
  return rawId.startsWith("VL") ? rawId.slice(2) : rawId;
}

export function parsePlaylist(
  input:
    | YtPlaylist
    | YTNodes.Playlist
    | YTNodes.GridPlaylist
    | YTNodes.GridShow
    | YTNodes.LockupView
    | YTNodes.MusicTwoRowItem
    | undefined
    | null,
): Playlist | undefined {
  if (!input) return undefined;

  if (input instanceof YTNodes.Playlist) {
    if (!input.id) return undefined;
    const id = normalizePlaylistId(input.id);
    const bestThumb = getBestThumbnail(input.thumbnails);
    return new Playlist({
      playlistId: `youtube-playlist:${id}`,
      playlistName: input.title?.text,
      playlistCoverpath: formatThumbnailUrl(bestThumb?.url),
      playlistSongCount: parseInt(input.video_count?.text ?? "0") || 0,
    });
  }

  if (input instanceof YTNodes.GridPlaylist) {
    if (!input.id) return undefined;
    const id = normalizePlaylistId(input.id);
    const bestThumb = getBestThumbnail(input.thumbnails);
    return new Playlist({
      playlistId: `youtube-playlist:${id}`,
      playlistName: input.title?.text,
      playlistCoverpath: formatThumbnailUrl(bestThumb?.url),
      playlistSongCount: parseInt(input.video_count?.text ?? "0") || 0,
    });
  }

  if (input instanceof YTNodes.GridShow) {
    return new Playlist({
      playlistName: input.title?.text,
    });
  }

  if (input instanceof YTNodes.LockupView) {
    if (!input.content_id) return undefined;
    const id = normalizePlaylistId(input.content_id);
    return new Playlist({
      playlistId: `youtube-playlist:${id}`,
      playlistName: input.metadata?.title?.text,
    });
  }

  if (input instanceof YTNodes.MusicTwoRowItem) {
    if (!input.id) return undefined;
    const isPlaylist =
      input.item_type === "playlist" ||
      input.id.startsWith("VL") ||
      input.id.startsWith("PL") ||
      input.id.startsWith("LM");
    if (!isPlaylist) return undefined;
    const id = normalizePlaylistId(input.id);
    const bestThumb = getBestThumbnail(input.thumbnail);
    return new Playlist({
      playlistId: `youtube-playlist:${id}`,
      playlistName: input.title?.text,
      playlistCoverpath: formatThumbnailUrl(bestThumb?.url),
      playlistSongCount: parseInt(input.item_count ?? "0") || 0,
    });
  }

  if (input.item_type !== "playlist") return undefined;
  if (!input.id) return undefined;
  const id = normalizePlaylistId(input.id);

  return new Playlist({
    playlistId: `youtube-playlist:${id}`,
    playlistName: input.title,
    playlistCoverpath: formatThumbnailUrl(
      getBestThumbnail(input.thumbnail?.contents)?.url,
    ),
    playlistSongCount: parseInt(input.song_count ?? "0") || 0,
  });
}

type SongMetadata = {
  id?: string;
  name?: string;
  title?: string;
  author?: string;
  channel?: { id?: string; name?: string };
  channel_id?: string;
  thumbnails?: Thumbnail[];
};

export function parseArtist(
  input?:
    | YTNodes.MusicResponsiveListItem
    | Misc.Author
    | SongMetadata
    | null,
): Artist | undefined {
  if (!input) return undefined;

  if (input instanceof Misc.Author) {
    if (!input.name) return undefined;
    return new Artist({
      artistId: input.id ? `youtube-artist:${input.id}` : undefined,
      artistName: input.name,
      artistCoverpath: input.best_thumbnail?.url,
    });
  }

  if (input instanceof YTNodes.MusicResponsiveListItem) {
    if (input.item_type !== "artist" || !input.id) return undefined;
    return new Artist({
      artistId: `youtube-artist:${input.id}`,
      artistName: input.name,
      artistCoverpath: getBestThumbnail(input.thumbnail?.contents)?.url,
    });
  }

  const name = input.author ?? input.channel?.name ?? input.name ?? input.title;
  if (!name) return undefined;

  const id = input.channel_id ?? input.channel?.id ?? input.id;
  const thumb = input.thumbnails;

  return new Artist({
    artistId: id ? `youtube-artist:${id}` : undefined,
    artistName: name,
    artistCoverpath: getBestThumbnail(thumb)?.url,
  });
}

export function parseAlbum(
  input?:
    | YTNodes.MusicResponsiveListItem
    | SongMetadata
    | null,
): Album | undefined {
  if (!input) return undefined;

  if (input instanceof YTNodes.MusicResponsiveListItem) {
    if (input.item_type !== "album" || !input.id) return undefined;
    return new Album({
      albumId: `youtube-album:${input.id}`,
      albumName: input.album?.name ?? input.title ?? input.name,
      albumArtist: input.artists?.[0]?.name ?? input.author?.name,
      albumCoverpathHigh: getBestThumbnail(input.thumbnail?.contents)?.url,
      albumCoverpathLow: getBestThumbnail(input.thumbnail?.contents)?.url,
      albumSongCount: parseInt(input.song_count ?? input.item_count ?? "0") || 0,
    });
  }

  const name = input.name ?? input.title;
  if (!name) return undefined;

  return new Album({
    albumId: input.id ? `youtube-album:${input.id}` : undefined,
    albumName: name,
    albumCoverpathHigh: getBestThumbnail(input.thumbnails)?.url,
    albumCoverpathLow: getBestThumbnail(input.thumbnails)?.url,
  });
}

function getHeaderTitle(header: unknown): string | undefined {
  if (
    header instanceof YTNodes.MusicResponsiveHeader ||
    header instanceof YTNodes.MusicDetailHeader ||
    header instanceof YTNodes.MusicImmersiveHeader ||
    header instanceof YTNodes.MusicVisualHeader
  ) {
    return header.title.text || undefined;
  }
  if (header instanceof YTNodes.MusicHeader) {
    return header.title?.text || undefined;
  }
  if (header instanceof YTNodes.MusicEditablePlaylistDetailHeader) {
    return getHeaderTitle(header.header);
  }
  return undefined;
}

function getHeaderThumbnail(header: unknown): string | undefined {
  if (
    header instanceof YTNodes.MusicResponsiveHeader ||
    header instanceof YTNodes.MusicImmersiveHeader
  ) {
    return formatThumbnailUrl(getBestThumbnail(header.thumbnail?.contents)?.url);
  }
  if (header instanceof YTNodes.MusicDetailHeader) {
    return formatThumbnailUrl(getBestThumbnail(header.thumbnails)?.url);
  }
  if (header instanceof YTNodes.MusicVisualHeader) {
    return formatThumbnailUrl(getBestThumbnail(header.thumbnail)?.url);
  }
  if (header instanceof YTNodes.MusicEditablePlaylistDetailHeader) {
    return getHeaderThumbnail(header.header);
  }
  return undefined;
}

export function parseMusicAlbumPage(
  browseId: string,
  album: YTMusic.Album,
): Album | undefined {
  const title = getHeaderTitle(album.header);
  if (!title) return undefined;
  let artistName: string | undefined;
  if (album.header instanceof YTNodes.MusicDetailHeader) {
    artistName = album.header.author?.name;
  } else if (album.header instanceof YTNodes.MusicResponsiveHeader) {
    artistName = album.header.strapline_text_one.text || undefined;
  }
  const cover =
    getHeaderThumbnail(album.header) ??
    formatThumbnailUrl(getBestThumbnail(album.background?.contents)?.url);
  return new Album({
    albumId: `youtube-album:${browseId}`,
    albumName: title,
    albumArtist: artistName,
    albumCoverpathHigh: cover,
    albumCoverpathLow: cover,
    albumSongCount: album.contents.length,
  });
}

export function parseMusicArtistPage(
  channelId: string,
  artist: YTMusic.Artist,
): Artist | undefined {
  const name = getHeaderTitle(artist.header);
  if (!name) return undefined;
  const cover = getHeaderThumbnail(artist.header);
  return new Artist({
    artistId: `youtube-artist:${channelId}`,
    artistName: name,
    artistCoverpath: cover,
  });
}

export function parseYoutubeChannel(
  channelId: string,
  channel: YT.Channel,
): Artist | undefined {
  const name = channel.metadata.title;
  if (!name) return undefined;
  const cover = formatThumbnailUrl(
    getBestThumbnail(channel.metadata.avatar)?.url ??
      getBestThumbnail(channel.metadata.thumbnail)?.url,
  );
  return new Artist({
    artistId: `youtube-artist:${channelId}`,
    artistName: name,
    artistCoverpath: cover,
  });
}

export function parseMusicPlaylistPage(
  playlistId: string,
  playlist: YTMusic.Playlist,
): Playlist | undefined {
  const title = getHeaderTitle(playlist.header);
  if (!title) return undefined;
  const id = normalizePlaylistId(playlistId);
  const cover =
    getHeaderThumbnail(playlist.header) ??
    formatThumbnailUrl(getBestThumbnail(playlist.background?.contents)?.url);
  return new Playlist({
    playlistId: `youtube-playlist:${id}`,
    playlistName: title,
    playlistCoverpath: cover,
    playlistSongCount: playlist.items.length,
  });
}

export function parseYoutubePlaylistPage(
  playlistId: string,
  playlist: YT.Playlist,
): Playlist | undefined {
  const title = playlist.info.title;
  if (!title) return undefined;
  const id = normalizePlaylistId(playlistId);
  const cover = formatThumbnailUrl(
    getBestThumbnail(playlist.info.thumbnails)?.url,
  );
  const count = parseInt(playlist.info.total_items, 10) || playlist.items.length;
  return new Playlist({
    playlistId: `youtube-playlist:${id}`,
    playlistName: title,
    playlistCoverpath: cover,
    playlistSongCount: count,
  });
}
