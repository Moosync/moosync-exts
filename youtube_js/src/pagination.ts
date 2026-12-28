import {
  APIResponseTypes,
  Helpers,
  MusicPlaylistShelfContinuation,
  MusicShelfContinuation,
  ReloadContinuationItemsCommand,
  YT,
  YTMusic,
  YTNodes,
} from "youtubei.js";

export type ContinuationKind = "ytm" | "yt";

export interface DecodedPageToken {
  kind: ContinuationKind;
  token: string;
}

export interface ExtractedContinuationPage {
  items: Helpers.YTNode[];
  nextPageToken?: string;
}

const YTM_TOKEN_PREFIX = "ytm:";
const YT_TOKEN_PREFIX = "yt:";
const RECOMMENDED_VIDEO_STYLE = "PLAYLIST_VIDEO_RENDERER_STYLE_RECOMMENDED_VIDEO";

export function encodePageToken(kind: ContinuationKind, token: string): string {
  const prefix = kind === "ytm" ? YTM_TOKEN_PREFIX : YT_TOKEN_PREFIX;
  return `${prefix}${token}`;
}

export function decodePageToken(
  pageToken: string | undefined,
): DecodedPageToken | undefined {
  const trimmed = pageToken?.trim();
  if (!trimmed) return undefined;
  if (trimmed.startsWith(YTM_TOKEN_PREFIX)) {
    const token = trimmed.slice(YTM_TOKEN_PREFIX.length).trim();
    return token ? { kind: "ytm", token } : undefined;
  }
  if (trimmed.startsWith(YT_TOKEN_PREFIX)) {
    const token = trimmed.slice(YT_TOKEN_PREFIX.length).trim();
    return token ? { kind: "yt", token } : undefined;
  }
  return undefined;
}

function extractContinuationFromItem(
  item: YTNodes.ContinuationItem | YTNodes.ContinuationItemView,
): string | undefined {
  const command = item.endpoint.command;
  if (command?.is(YTNodes.ContinuationCommand)) {
    const req = command.buildRequest();
    const token = req.continuation?.trim();
    return token || undefined;
  }
  return undefined;
}

function extractContinuationFromNodes(
  nodes: Iterable<Helpers.YTNode> | undefined,
): string | undefined {
  if (!nodes) return undefined;
  for (const node of nodes) {
    if (
      node.is(YTNodes.ContinuationItem) ||
      node.is(YTNodes.ContinuationItemView)
    ) {
      const token = extractContinuationFromItem(node);
      if (token) return token;
    }
  }
  return undefined;
}

function extractActionContents(
  page: APIResponseTypes.IParsedResponse,
): Helpers.YTNode[] {
  const appendAction = page.on_response_received_actions?.firstOfType(
    YTNodes.AppendContinuationItemsAction,
  );
  if (appendAction?.contents) {
    return [...appendAction.contents];
  }
  const reloadCmd = page.on_response_received_endpoints?.firstOfType(
    ReloadContinuationItemsCommand,
  );
  if (reloadCmd?.contents) {
    return [...reloadCmd.contents];
  }
  return [];
}

export function extractMusicPlaylistNextToken(
  playlist: YTMusic.Playlist,
): string | undefined {
  const shelf = playlist.page.contents_memo?.getType(
    YTNodes.MusicPlaylistShelf,
  )?.[0];
  const raw =
    shelf?.continuation?.trim() ||
    extractContinuationFromNodes(playlist.contents);
  return raw ? encodePageToken("ytm", raw) : undefined;
}

export function extractYtPlaylistNextToken(
  playlist: YT.Playlist,
): string | undefined {
  const sectionList = playlist.memo.getType(YTNodes.SectionList)[0];
  const candidates = playlist.memo.getType(
    YTNodes.ContinuationItem,
    YTNodes.ContinuationItemView,
  );
  const target = sectionList
    ? candidates.find((node) => !sectionList.contents.includes(node))
    : candidates[0];
  if (!target) return undefined;
  const raw = extractContinuationFromItem(target);
  return raw ? encodePageToken("yt", raw) : undefined;
}

export function extractArtistShelfNextToken(
  shelf: YTNodes.MusicPlaylistShelf,
): string | undefined {
  const raw =
    shelf.continuation?.trim() || extractContinuationFromNodes(shelf.contents);
  return raw ? encodePageToken("ytm", raw) : undefined;
}

export function extractAlbumNextToken(album: YTMusic.Album): string | undefined {
  const shelf = album.page.contents_memo?.getType(YTNodes.MusicShelf)?.[0];
  const raw =
    shelf?.continuation?.trim() || extractContinuationFromNodes(album.contents);
  return raw ? encodePageToken("ytm", raw) : undefined;
}

export function extractYtmBrowseContinuation(
  page: APIResponseTypes.IParsedResponse,
): ExtractedContinuationPage {
  if (page.continuation_contents?.is(MusicPlaylistShelfContinuation)) {
    const cont = page.continuation_contents;
    const items = [...cont.contents];
    const raw =
      cont.continuation?.trim() || extractContinuationFromNodes(cont.contents);
    return {
      items,
      nextPageToken: raw ? encodePageToken("ytm", raw) : undefined,
    };
  }
  if (page.continuation_contents?.is(MusicShelfContinuation)) {
    const cont = page.continuation_contents;
    const items = [...cont.contents];
    const raw =
      cont.continuation?.trim() || extractContinuationFromNodes(cont.contents);
    return {
      items,
      nextPageToken: raw ? encodePageToken("ytm", raw) : undefined,
    };
  }
  const items = extractActionContents(page);
  const raw = extractContinuationFromNodes(items);
  return {
    items,
    nextPageToken: raw ? encodePageToken("ytm", raw) : undefined,
  };
}

export function extractYtPlaylistContinuation(
  page: APIResponseTypes.IParsedResponse,
): ExtractedContinuationPage {
  const rawItems = extractActionContents(page);
  const raw = extractContinuationFromNodes(rawItems);
  const items = rawItems.filter(
    (item) =>
      !(
        item.is(YTNodes.PlaylistVideo) &&
        item.style === RECOMMENDED_VIDEO_STYLE
      ),
  );
  return {
    items,
    nextPageToken: raw ? encodePageToken("yt", raw) : undefined,
  };
}
