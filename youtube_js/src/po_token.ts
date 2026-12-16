import { BotGuardClient, getChallenge } from "bgutils-js/botguard";
import { WebPoMinter } from "bgutils-js/webpo";
import { buildURL, getHeaders } from "bgutils-js/utils";
import type { FetchFunction, WebPoSignalOutput } from "bgutils-js/shared-types";
import { installBotGuardPolyfills } from "./bg_polyfill";

const YOUTUBE_REQUEST_KEY = "O43z0dpjhgX20SCx4KAo";
const MAX_BOTGUARD_ATTEMPTS = 3;
const DEFAULT_TTL_SECONDS = 43200;
const REFRESH_MARGIN_SECONDS = 300;

interface CachedMinter {
  bgClient: BotGuardClient;
  minter: WebPoMinter;
  expiresAtMs: number;
}

export class PoTokenProvider {
  private readonly fetchFunction: FetchFunction;
  private cachedMinter?: CachedMinter;

  constructor(fetchFunction: FetchFunction) {
    this.fetchFunction = fetchFunction;
  }

  public async mint(contentBinding: string): Promise<string | undefined> {
    if (!contentBinding) {
      return undefined;
    }

    const minter = await this.getOrCreateMinter();
    if (!minter) {
      return undefined;
    }

    try {
      return await minter.mintAsWebsafeString(contentBinding);
    } catch (err) {
      console.error("Failed to mint PO token from cached minter", err);
      await this.cachedMinter?.bgClient.shutdown().catch(() => {});
      this.cachedMinter = undefined;
      return undefined;
    }
  }

  private async getOrCreateMinter(): Promise<WebPoMinter | undefined> {
    if (this.cachedMinter) {
      if (Date.now() < this.cachedMinter.expiresAtMs) {
        return this.cachedMinter.minter;
      }
      await this.cachedMinter.bgClient.shutdown().catch(() => {});
      this.cachedMinter = undefined;
    }

    installBotGuardPolyfills();

    for (let attempt = 1; attempt <= MAX_BOTGUARD_ATTEMPTS; attempt++) {
      try {
        const result = await this.initializeMinter();
        if (result) {
          this.cachedMinter = result;
          return result.minter;
        }
      } catch (err) {
        console.warn(`BotGuard PO token init attempt ${attempt} failed`, err);
      }
    }

    return undefined;
  }

  private async initializeMinter(): Promise<CachedMinter | undefined> {
    const challenge = await getChallenge({
      requestKey: YOUTUBE_REQUEST_KEY,
      fetchFunction: this.fetchFunction,
    });

    const interpreterJs =
      challenge.interpreterJavascript
        ?.privateDoNotAccessOrElseSafeScriptWrappedValue;
    if (!interpreterJs || !challenge.globalName || !challenge.program) {
      return undefined;
    }

    // NOSONAR: BotGuard requires dynamic evaluation of its interpreter VM script
    const initInterpreter = new Function(interpreterJs);
    initInterpreter();

    const bgClient = await BotGuardClient.create({
      globalName: challenge.globalName,
      globalObject: globalThis,
      program: challenge.program,
    });

    let initialized = false;
    try {
      const webPoSignalOutput: WebPoSignalOutput = [];
      const botguardResponse = await bgClient.snapshot({ webPoSignalOutput });
      if (!botguardResponse || !webPoSignalOutput[0]) {
        return undefined;
      }

      const itResponse = await this.fetchFunction(buildURL("GenerateIT", false), {
        method: "POST",
        headers: getHeaders(),
        body: JSON.stringify([YOUTUBE_REQUEST_KEY, botguardResponse]),
      });
      if (!itResponse.ok) {
        return undefined;
      }

      const rawJson: unknown = await itResponse.json();
      if (!Array.isArray(rawJson)) {
        return undefined;
      }

      const integrityToken =
        typeof rawJson[0] === "string" ? rawJson[0] : undefined;
      const estimatedTtlSecs =
        typeof rawJson[1] === "number" ? rawJson[1] : DEFAULT_TTL_SECONDS;
      const mintRefreshThreshold =
        typeof rawJson[2] === "number" ? rawJson[2] : undefined;
      const websafeFallbackToken =
        typeof rawJson[3] === "string" ? rawJson[3] : undefined;

      if (!integrityToken) {
        return undefined;
      }

      const minter = await WebPoMinter.create(
        {
          integrityToken,
          estimatedTtlSecs,
          mintRefreshThreshold,
          websafeFallbackToken,
        },
        webPoSignalOutput,
      );

      const ttlSeconds = Math.max(
        60,
        estimatedTtlSecs - REFRESH_MARGIN_SECONDS,
      );
      initialized = true;
      return {
        bgClient,
        minter,
        expiresAtMs: Date.now() + ttlSeconds * 1000,
      };
    } finally {
      if (!initialized) {
        await bgClient.shutdown().catch(() => {});
      }
    }
  }
}
