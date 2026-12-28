export type YoutubeUrlTarget =
  | { kind: "song"; videoId: string }
  | { kind: "playlist"; playlistId: string; rawUrl: string }
  | { kind: "album"; browseId: string }
  | { kind: "artist"; channelId: string }
  | { kind: "resolve_channel"; rawUrl: string };

export type QueryClassification =
  | { kind: "youtube"; target: YoutubeUrlTarget }
  | { kind: "foreign_url" }
  | { kind: "unsupported_youtube_url" }
  | { kind: "search_term" };

const YOUTUBE_HOSTS = new Set([
  "youtube.com",
  "www.youtube.com",
  "m.youtube.com",
  "music.youtube.com",
  "youtu.be",
]);

function stripAngleBrackets(input: string): string {
  const trimmed = input.trim();
  if (trimmed.startsWith("<") && trimmed.endsWith(">")) {
    return trimmed.slice(1, -1).trim();
  }
  return trimmed;
}

function isUrlLike(input: string): boolean {
  const lower = input.toLowerCase();
  return (
    lower.startsWith("http://") ||
    lower.startsWith("https://") ||
    lower.startsWith("spotify:")
  );
}

function isValidVideoId(id: string): boolean {
  return /^[a-zA-Z0-9_-]{11}$/.test(id);
}

export function classifyQuery(query: string): QueryClassification {
  const cleaned = stripAngleBrackets(query);
  if (!cleaned) {
    return { kind: "search_term" };
  }
  if (!isUrlLike(cleaned)) {
    return { kind: "search_term" };
  }
  if (cleaned.toLowerCase().startsWith("spotify:")) {
    return { kind: "foreign_url" };
  }

  let parsed: URL;
  try {
    parsed = new URL(cleaned);
  } catch {
    return { kind: "foreign_url" };
  }

  const host = parsed.hostname.toLowerCase();
  if (!YOUTUBE_HOSTS.has(host)) {
    return { kind: "foreign_url" };
  }

  const segments = parsed.pathname.split("/").filter(Boolean);

  if (host === "youtu.be") {
    const candidate = segments[0] ?? "";
    if (isValidVideoId(candidate)) {
      return { kind: "youtube", target: { kind: "song", videoId: candidate } };
    }
    return { kind: "unsupported_youtube_url" };
  }

  const first = segments[0] ?? "";
  const second = segments[1] ?? "";

  if (first === "watch") {
    const videoId = parsed.searchParams.get("v") ?? "";
    if (videoId && isValidVideoId(videoId)) {
      return { kind: "youtube", target: { kind: "song", videoId } };
    }
    const listId = parsed.searchParams.get("list") ?? "";
    if (listId) {
      return {
        kind: "youtube",
        target: { kind: "playlist", playlistId: listId, rawUrl: cleaned },
      };
    }
    return { kind: "unsupported_youtube_url" };
  }

  if (
    (first === "shorts" ||
      first === "live" ||
      first === "embed" ||
      first === "v") &&
    isValidVideoId(second)
  ) {
    return { kind: "youtube", target: { kind: "song", videoId: second } };
  }

  if (first === "playlist") {
    const listId = parsed.searchParams.get("list") ?? "";
    if (listId) {
      return {
        kind: "youtube",
        target: { kind: "playlist", playlistId: listId, rawUrl: cleaned },
      };
    }
    return { kind: "unsupported_youtube_url" };
  }

  if (first === "browse" && second.startsWith("MPREb_")) {
    return { kind: "youtube", target: { kind: "album", browseId: second } };
  }

  if (first === "channel" && second.startsWith("UC")) {
    return { kind: "youtube", target: { kind: "artist", channelId: second } };
  }

  if (first.startsWith("@") && first.length > 1) {
    return {
      kind: "youtube",
      target: { kind: "resolve_channel", rawUrl: cleaned },
    };
  }

  if ((first === "c" || first === "user") && second.length > 0) {
    return {
      kind: "youtube",
      target: { kind: "resolve_channel", rawUrl: cleaned },
    };
  }

  return { kind: "unsupported_youtube_url" };
}
