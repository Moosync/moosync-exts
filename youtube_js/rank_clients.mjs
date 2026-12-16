import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const INDEX_TS_PATH = path.join(__dirname, "src", "index.ts");
const PACKAGE_JSON_PATH = path.join(__dirname, "package.json");
const BUILD_PATH = path.join(__dirname, "BUILD");

const TEST_VIDEOS = [
  "B6-CgdJYHZA", // Linkin Park - From the Inside
  "h0OK2oOG1no", // Linkin Park - Heavy Is the Crown
  "1uPYLm79oFo", // Linkin Park - In Pieces
  "eVTXPUF4Oz4", // Linkin Park - In the End
  "kXYiU_JCYtU", // Linkin Park - Numb
  "jNQXAC9IVRw", // Me at the zoo
  "dQw4w9WgXcQ", // Rick Astley - Never Gonna Give You Up
  "9bZkp7q19f0", // PSY - Gangnam Style
  "kJQP7kiw5Fk", // Luis Fonsi - Despacito
  "JGwWNGJdvx8", // Ed Sheeran - Shape of You
  "OPf0YbXqDm0", // Mark Ronson - Uptown Funk
  "fJ9rUzIMcZQ", // Queen - Bohemian Rhapsody
  "hT_nvWreIhq", // OneRepublic - Counting Stars
  "RgKAFK5djSk", // Wiz Khalifa - See You Again
  "YQHsXMglC9A", // Adele - Hello
  "09R8_2nJtjg", // Maroon 5 - Sugar
  "CevxZvSJLk8", // Katy Perry - Roar
  "pRpeEdMmmQ0", // Shakira - Waka Waka
  "2Vv-BfVoq4g", // Ed Sheeran - Perfect
  "nfWlot6h_JM", // Taylor Swift - Shake It Off
  "uelHwf8o7_U", // Eminem - Love The Way You Lie
  "SlPhMPnQ58k", // Maroon 5 - Memories
  "60ItHLz5WEA", // Alan Walker - Faded
  "YqeW9_5kURI", // Major Lazer - Lean On
  "papuvlVeZg8", // Clean Bandit - Rockabye
];

async function loadYoutubeJs() {
  try {
    return await import("youtubei.js");
  } catch {
    const bazelNodeModules = path.resolve(
      __dirname,
      "..",
      "bazel-bin",
      "youtube_js",
      "node_modules",
      "youtubei.js",
      "dist",
      "src",
      "platform",
      "node.js",
    );
    return await import(pathToFileURL(bazelNodeModules).href);
  }
}

function readCurrentPriority(indexSource) {
  const match = indexSource.match(
    /const CLIENT_PRIORITY:\s*StreamClient\[\]\s*=\s*\[([\s\S]*?)\];/,
  );
  if (!match) {
    throw new Error("Could not find CLIENT_PRIORITY in src/index.ts");
  }
  return [...match[1].matchAll(/"([A-Z0-9_]+)"/g)].map((m) => m[1]);
}

function collectAudioFormats(streamingData, client) {
  const candidates = [];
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

async function resolveAndVerifyStream(yt, streamingData, client) {
  if (streamingData?.hlsManifestUrl) {
    const res = await fetch(streamingData.hlsManifestUrl);
    return res.status === 200 || res.status === 206;
  }

  const candidates = collectAudioFormats(streamingData, client);
  for (const format of candidates) {
    let url = format.url;
    if (format.signatureCipher || format.cipher) {
      url = await yt.session.player.decipher(
        format.url,
        format.signatureCipher,
        format.cipher,
      );
    } else if (client === "WEB" && url) {
      url = await yt.session.player.decipher(url);
    }
    if (!url) continue;

    const headProbe = await fetch(url, { headers: { Range: "bytes=0-0" } });
    if (headProbe.status !== 200 && headProbe.status !== 206) {
      continue;
    }

    const clen = Number(format.contentLength ?? 0);
    if (clen > 1024 * 1024) {
      const start = Math.max(0, clen - 1024);
      const tailProbe = await fetch(url, {
        headers: { Range: `bytes=${start}-${clen - 1}` },
      });
      if (tailProbe.status !== 200 && tailProbe.status !== 206) {
        continue;
      }
    }
    return true;
  }
  return false;
}

function bumpPatch(version) {
  const parts = version.split(".").map((n) => parseInt(n, 10));
  if (parts.length !== 3 || parts.some(Number.isNaN)) {
    throw new Error(`Invalid semver version: ${version}`);
  }
  parts[2] += 1;
  return parts.join(".");
}

function updatePriorityAndVersion(indexSource, newPriority) {
  const formattedList = newPriority.map((c) => `  "${c}",`).join("\n");
  const updatedIndex = indexSource.replace(
    /const CLIENT_PRIORITY:\s*StreamClient\[\]\s*=\s*\[[\s\S]*?\];/,
    `const CLIENT_PRIORITY: StreamClient[] = [\n${formattedList}\n];`,
  );
  fs.writeFileSync(INDEX_TS_PATH, updatedIndex, "utf8");

  const pkg = JSON.parse(fs.readFileSync(PACKAGE_JSON_PATH, "utf8"));
  const nextVersion = bumpPatch(pkg.version);
  pkg.version = nextVersion;
  fs.writeFileSync(
    PACKAGE_JSON_PATH,
    `${JSON.stringify(pkg, null, 4)}\n`,
    "utf8",
  );

  const buildSrc = fs.readFileSync(BUILD_PATH, "utf8");
  const updatedBuild = buildSrc.replace(
    /version\s*=\s*"[^"]+"/,
    `version = "${nextVersion}"`,
  );
  fs.writeFileSync(BUILD_PATH, updatedBuild, "utf8");

  return nextVersion;
}

async function main() {
  const dryRun = process.argv.includes("--dry-run");
  const indexSource = fs.readFileSync(INDEX_TS_PATH, "utf8");
  const currentPriority = readCurrentPriority(indexSource);

  const { Innertube, Platform } = await loadYoutubeJs();
  Platform.shim.eval = (data, env) => {
    const properties = [];
    if (env.n) properties.push(`n: exportedVars.nFunction("${env.n}")`);
    if (env.sig) properties.push(`sig: exportedVars.sigFunction("${env.sig}")`);
    const code = `${data.output}\nreturn { ${properties.join(", ")} }`;
    return new Function(code)();
  };

  const yt = await Innertube.create({ retrieve_player: true });
  const stats = new Map(
    currentPriority.map((client, idx) => [
      client,
      { client, origIdx: idx, successes: 0, totalMs: 0 },
    ]),
  );

  for (const videoId of TEST_VIDEOS) {
    for (const client of currentPriority) {
      const entry = stats.get(client);
      const startedAt = Date.now();
      try {
        const res = await yt.actions.execute("/player", {
          videoId,
          client,
          racyCheckOk: true,
          contentCheckOk: true,
          playbackContext: {
            contentPlaybackContext: {
              vis: 0,
              splay: false,
              lactMilliseconds: "-1",
              signatureTimestamp: yt.session.player?.signature_timestamp,
            },
          },
        });
        const status = res.data?.playabilityStatus?.status;
        if (status && status !== "OK" && !res.data?.streamingData) {
          continue;
        }
        const ok = await resolveAndVerifyStream(
          yt,
          res.data?.streamingData,
          client,
        );
        if (ok) {
          entry.successes += 1;
          entry.totalMs += Date.now() - startedAt;
        }
      } catch {
        // Client failed for this video
      }
    }
  }

  const ranked = [...stats.values()].sort((a, b) => {
    if (b.successes !== a.successes) return b.successes - a.successes;
    const avgA = a.successes > 0 ? a.totalMs / a.successes : Infinity;
    const avgB = b.successes > 0 ? b.totalMs / b.successes : Infinity;
    if (Math.abs(avgA - avgB) > 1e-6) return avgA - avgB;
    return a.origIdx - b.origIdx;
  });

  console.log(`\nClient ranking across ${TEST_VIDEOS.length} videos:`);
  for (const r of ranked) {
    const avg = r.successes > 0 ? `${Math.round(r.totalMs / r.successes)}ms` : "-";
    console.log(
      `  ${r.client.padEnd(12)} ${String(r.successes).padStart(2)}/${TEST_VIDEOS.length}  avg=${avg}`,
    );
  }

  const newPriority = ranked.map((r) => r.client);
  const changed =
    newPriority.length !== currentPriority.length ||
    newPriority.some((c, i) => c !== currentPriority[i]);

  if (!changed) {
    console.log("\nPriority unchanged; version not bumped.");
    return;
  }

  console.log(`\nPriority changed: ${currentPriority.join(" -> ")}`);
  console.log(`New priority:     ${newPriority.join(" -> ")}`);

  if (dryRun) {
    console.log("Dry run: skipped writing files.");
    return;
  }

  const nextVersion = updatePriorityAndVersion(indexSource, newPriority);
  console.log(`Updated src/index.ts and bumped version to ${nextVersion}.`);
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
