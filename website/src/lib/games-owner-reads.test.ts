import { afterEach, describe, expect, it, vi } from "vitest";
import { fetchCatalogGame, fetchChainGames, fetchGameHistory } from "@/lib/games-portal";
import { gamesGet, isSessionExpired } from "@/lib/games-transport";

/**
 * The owner's catalog is read with the wallet session.
 *
 * These routes answer `401` without one, and the portal's whole job on a refusal is to say "sign in" rather than
 * "no games". That distinction is made here, in the transport, so it can be tested without a browser: a refused
 * session must be recognisable, and an unreadable ledger must not be mistaken for one.
 */

const TOKEN = "ab".repeat(32);
const GAME_ID = "0123456789abcdef0123456789abcdef";

function stub(body: unknown, status = 200) {
  const calls: Array<{ url: string; headers: Headers }> = [];
  vi.stubGlobal("fetch", async (input: RequestInfo | URL, init?: RequestInit) => {
    calls.push({ url: String(input), headers: new Headers(init?.headers) });
    return new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json" } });
  });
  return calls;
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("the session on a read", () => {
  it("is sent only when a caller supplies one", async () => {
    let calls = stub({ success: true, games: [] });
    await gamesGet("/api/games/status");
    expect(calls[0].headers.get("x-wallet-session")).toBeNull();

    calls = stub({ success: true, games: [] });
    await gamesGet("/api/games/status", { sessionToken: TOKEN });
    expect(calls[0].headers.get("x-wallet-session")).toBe(TOKEN);
  });

  it("is carried on the chain read, which is the owner's route", async () => {
    const calls = stub({ success: true, games: [] });
    await fetchChainGames(7, { sessionToken: TOKEN });
    expect(calls[0].url).toContain("/api/games/catalog?chain_id=7");
    expect(calls[0].headers.get("x-wallet-session")).toBe(TOKEN);
  });

  it("is carried on one game and on its audit trail", async () => {
    let calls = stub({ success: true, game_id: GAME_ID, chain_id: 7, name: "Neon Drift" });
    await fetchCatalogGame(GAME_ID, { sessionToken: TOKEN });
    expect(calls[0].url).toContain(`/api/games/catalog/${GAME_ID}`);
    expect(calls[0].headers.get("x-wallet-session")).toBe(TOKEN);

    calls = stub({ success: true, history: [] });
    await fetchGameHistory(GAME_ID, { sessionToken: TOKEN });
    expect(calls[0].url).toContain(`/api/games/catalog/${GAME_ID}/history`);
    expect(calls[0].headers.get("x-wallet-session")).toBe(TOKEN);
  });
});

describe("what a refusal means", () => {
  it("reads a refused session as a session that ended, in the service's own words", async () => {
    stub({ success: false, code: "auth_required", message: "sign in first" }, 401);
    const refused = await fetchChainGames(7, { sessionToken: TOKEN }).catch((error: unknown) => error);
    expect(isSessionExpired(refused)).toBe(true);
    expect((refused as { message: string }).message).toBe("sign in first");
  });

  it("does not read an unreadable ledger as a sign-out", async () => {
    // A 503 means nobody knows what is on the chain. Reporting it as an expired session would send a developer
    // to sign in again, which would change nothing.
    stub({ success: false, code: "chain_unavailable", message: "the ledger could not be read" }, 503);
    const unavailable = await fetchChainGames(7, { sessionToken: TOKEN }).catch((error: unknown) => error);
    expect(isSessionExpired(unavailable)).toBe(false);
    expect((unavailable as { status: number }).status).toBe(503);
  });

  it("does not read a stranger's 404 as a sign-out either", async () => {
    stub({ success: false, code: "not_found", message: "no such game" }, 404);
    const missing = await fetchCatalogGame(GAME_ID, { sessionToken: TOKEN }).catch((error: unknown) => error);
    expect(isSessionExpired(missing)).toBe(false);
    expect((missing as { message: string }).message).toBe("no such game");
  });
});
