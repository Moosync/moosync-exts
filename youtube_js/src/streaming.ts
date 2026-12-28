import { getArray, getNumber, getRecord, getString, isRecord } from "./parsers";

export interface PlaybackStreamFormat {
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

export interface PlaybackStreamCandidate {
  hlsManifestUrl?: string;
  serverAbrStreamingUrl?: string;
  expiresInSeconds?: string;
  formats?: PlaybackStreamFormat[];
  adaptiveFormats?: PlaybackStreamFormat[];
}

export type StreamClient =
  | "VISIONOS"
  | "IOS"
  | "ANDROID"
  | "ANDROID_VR"
  | "TV"
  | "TV_EMBEDDED"
  | "WEB";

export const CLIENT_PRIORITY: StreamClient[] = ["VISIONOS", "WEB"];

const CLIENT_INFO_MAP: Record<
  StreamClient,
  { clientName: number; clientVersion: string }
> = {
  VISIONOS: { clientName: 101, clientVersion: "0.1" },
  IOS: { clientName: 5, clientVersion: "20.10.4" },
  ANDROID: { clientName: 3, clientVersion: "20.10.38" },
  ANDROID_VR: { clientName: 28, clientVersion: "1.60.19" },
  TV: { clientName: 7, clientVersion: "7.20250319.10.00" },
  TV_EMBEDDED: { clientName: 85, clientVersion: "2.0" },
  WEB: { clientName: 1, clientVersion: "2.20250312.04.00" },
};

function parseStringOrNumber(
  obj: Record<string, unknown>,
  key: string,
): string | number | undefined {
  const val = obj[key];
  return typeof val === "string" || typeof val === "number" ? val : undefined;
}

function parseStreamFormat(raw: unknown): PlaybackStreamFormat | undefined {
  if (!isRecord(raw)) return undefined;
  const audioTrackRec = getRecord(raw, "audioTrack");
  const audioIsDefault =
    audioTrackRec && typeof audioTrackRec.audioIsDefault === "boolean"
      ? audioTrackRec.audioIsDefault
      : undefined;
  return {
    itag: getNumber(raw, "itag"),
    lastModified: parseStringOrNumber(raw, "lastModified"),
    xtags: getString(raw, "xtags"),
    mimeType: getString(raw, "mimeType"),
    audioQuality: getString(raw, "audioQuality"),
    bitrate: getNumber(raw, "bitrate"),
    approxDurationMs: parseStringOrNumber(raw, "approxDurationMs"),
    audioTrack:
      audioIsDefault !== undefined ? { audioIsDefault } : undefined,
    url: getString(raw, "url"),
    signatureCipher: getString(raw, "signatureCipher"),
    cipher: getString(raw, "cipher"),
  };
}

function parseFormatList(
  obj: Record<string, unknown>,
  key: string,
): PlaybackStreamFormat[] | undefined {
  const arr = getArray(obj, key);
  if (!arr) return undefined;
  const formats: PlaybackStreamFormat[] = [];
  for (const item of arr) {
    const parsed = parseStreamFormat(item);
    if (parsed) formats.push(parsed);
  }
  return formats;
}

export function parseStreamingCandidate(
  raw: unknown,
): PlaybackStreamCandidate | undefined {
  if (!isRecord(raw)) return undefined;
  return {
    hlsManifestUrl: getString(raw, "hlsManifestUrl"),
    serverAbrStreamingUrl: getString(raw, "serverAbrStreamingUrl"),
    expiresInSeconds: getString(raw, "expiresInSeconds"),
    formats: parseFormatList(raw, "formats"),
    adaptiveFormats: parseFormatList(raw, "adaptiveFormats"),
  };
}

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

export function buildSabrStreamUrl(
  responseData: unknown,
  client: StreamClient,
  poToken?: string,
  decipheredUrl?: string,
): string | undefined {
  const streamingData = parseStreamingCandidate(
    getRecord(responseData, "streamingData"),
  );
  const serverAbrUrl =
    decipheredUrl ?? streamingData?.serverAbrStreamingUrl;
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

export function collectAudioFormats(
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
