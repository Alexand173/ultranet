import { afterEach, describe, expect, it, vi } from "vitest";
import {
  GAMES_WRITE_TIMEOUT_MS,
  UNSENT_REQUEST_MESSAGE,
  gamesPost,
  isGamesApiError,
} from "./games-transport";

/**
 * What a request that never reached the service says, and what it must not say.
 *
 * The case that motivated this file, measured 2026-12-11: a browser on `https://www.ultranetwork.cc` is refused
 * at preflight by the games service, which allows only the apex. The player saw the browser's own `TypeError`
 * — "Failed to fetch" — because nothing translated it. The translation must not name CORS either: an offline
 * device produces the same error, and the service is never asked which one it was.
 */
describe("a request that produced no response", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });

  it("says it was not sent, and does not claim to know why", async () => {
    vi.stubGlobal("fetch", () => Promise.reject(new TypeError("Failed to fetch")));

    const failure = await gamesPost("/api/games/auth/challenge", { address: "x" }).catch((error: unknown) => error);

    expect(isGamesApiError(failure)).toBe(true);
    if (!isGamesApiError(failure)) throw new Error("expected a GamesApiError");
    expect(failure.code).toBe("request_not_sent");
    // 0 is "no answer". A refusal by the service is a status the service chose.
    expect(failure.status).toBe(0);
    expect(failure.message).toBe(UNSENT_REQUEST_MESSAGE);
    // The one cause a browser never reports must not be asserted as the cause.
    expect(failure.message.toLowerCase()).not.toContain("cors");
    expect(failure.message.toLowerCase()).not.toContain("origin");
  });

  it("keeps the service's own words when the service did answer", async () => {
    vi.stubGlobal(
      "fetch",
      async () =>
        new Response(JSON.stringify({ success: false, code: "auth_failed", message: "the sign-in could not be verified" }), {
          status: 401,
          headers: { "Content-Type": "application/json" },
        }),
    );

    await expect(gamesPost("/api/games/auth/verify", {})).rejects.toMatchObject({
      status: 401,
      code: "auth_failed",
      message: "the sign-in could not be verified",
    });
  });

  it("still reports our own deadline as a timeout, not as an unsent request", async () => {
    vi.useFakeTimers();
    vi.stubGlobal(
      "fetch",
      (_url: string, init?: RequestInit) =>
        new Promise((_resolve, reject) => {
          const abort = () => {
            const error = new Error("The operation was aborted");
            error.name = "AbortError";
            reject(error);
          };
          if (init?.signal?.aborted) abort();
          else init?.signal?.addEventListener("abort", abort, { once: true });
        }),
    );

    const pending = gamesPost("/api/games/verifiers", {}).catch((error: unknown) => error);
    await vi.advanceTimersByTimeAsync(GAMES_WRITE_TIMEOUT_MS + 10);
    const failure = await pending;

    expect(isGamesApiError(failure)).toBe(true);
    if (!isGamesApiError(failure)) throw new Error("expected a GamesApiError");
    expect(failure.code).toBe("timeout");
    expect(failure.status).toBe(504);
  });

  it("leaves an abort the caller asked for alone", async () => {
    // A caller who navigated away cancelled the request; that is not a network fault to report.
    vi.stubGlobal("fetch", (_url: string, init?: RequestInit) => {
      const error = new Error("The operation was aborted");
      error.name = "AbortError";
      return init?.signal?.aborted ? Promise.reject(error) : new Promise(() => undefined);
    });
    const controller = new AbortController();
    controller.abort();

    const failure = await gamesPost("/api/games/explore", {}, { signal: controller.signal }).catch(
      (error: unknown) => error,
    );

    expect(isGamesApiError(failure)).toBe(false);
    expect((failure as Error).name).toBe("AbortError");
  });
});
