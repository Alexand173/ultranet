import { describe, expect, it } from "vitest";
import {
  internalLaunchPath,
  launchTarget,
  lockOfferable,
  playErrorMessage,
  playLaunch,
  playReadiness,
  type PlayWallet,
} from "@/lib/games-play";
import { GamesApiError } from "@/lib/games-transport";
import type { GamesSession } from "@/lib/games-session";
import type { GameSummary } from "@/lib/games.types";

const ADDRESS = "20e0c645507c430f56dbade6619ce6d3796ea13ff91bf7c7b4ab9c05f20a7851";
const OTHER_ADDRESS = "3b8ef38ada262f3290bbab6a89b9ae436921f13a8900493af925dde29487ee3c";
const NOW = 1_800_000_000;

function game(overrides: Partial<GameSummary> = {}): GameSummary {
  return {
    gameId: "0".repeat(32),
    chainId: 3,
    // Not a built-in game: no runtime block, so the declared fields are the whole truth for it.
    runtime: null,
    name: "Test game",
    description: "A game the tests play with.",
    category: "strategy",
    categoryLabel: "Strategy",
    hosting: "owner_hosted",
    hostingLabel: "Owner-hosted",
    token: "none",
    tokenLabel: "No token",
    endpoint: "https://game.example/play",
    resultsVerified: false,
    publishedAt: NOW - 86_400,
    endpointStatus: "healthy",
    endpointCheckedAt: NOW - 60,
    endpointSource: "probe",
    ...overrides,
  };
}

function session(overrides: Partial<GamesSession> = {}): GamesSession {
  return { token: "token-for-the-test", address: ADDRESS, expiresAt: NOW + 600, ...overrides };
}

const lockedWallet: PlayWallet = { address: ADDRESS, unlocked: false };
const unlockedWallet: PlayWallet = { address: ADDRESS, unlocked: true };
const noWallet: PlayWallet = { address: null, unlocked: false };

describe("opening a game's page", () => {
  it("offers a launch target without any wallet having been seen", () => {
    // Browsing and reading the page are public; the target is what PLAY would open, not something it opens.
    expect(launchTarget(game())).toBe("https://game.example/play");
  });

  it("asks for nothing at all until PLAY, and even then never signs with no wallet", () => {
    expect(playReadiness(game(), null, noWallet, NOW)).toEqual({ kind: "unlock" });
  });
});

describe("PLAY without a session", () => {
  it("asks to unlock the wallet rather than signing with a locked key", () => {
    expect(playReadiness(game(), null, lockedWallet, NOW)).toEqual({ kind: "unlock" });
  });

  it("signs in first when a wallet is unlocked", () => {
    expect(playReadiness(game(), null, unlockedWallet, NOW)).toEqual({ kind: "sign-in" });
  });

  it("signs in again when the session has expired", () => {
    const expired = session({ expiresAt: NOW - 1 });
    expect(playReadiness(game(), expired, unlockedWallet, NOW)).toEqual({ kind: "sign-in" });
  });

  it("does not accept a session that names somebody else's wallet", () => {
    const foreign = session({ address: OTHER_ADDRESS });
    expect(playReadiness(game(), foreign, unlockedWallet, NOW)).toEqual({ kind: "sign-in" });
  });
});

describe("a locked wallet holds no session", () => {
  it("is never ready, even holding a live session for its own address", () => {
    // A session is a bearer credential: the service checks the token on its own, never a signature, so a token
    // whose key has been wiped is still spendable. A page that treated one as live would launch a player into a
    // game on a session nobody can prove, and the lock would have changed nothing.
    expect(playReadiness(game(), session(), lockedWallet, NOW)).toEqual({ kind: "unlock" });
  });

  it("asks for the key back rather than reporting an expired session", () => {
    expect(playReadiness(game(), session({ expiresAt: NOW - 1 }), lockedWallet, NOW)).toEqual({ kind: "unlock" });
  });

  it("needs a fresh challenge after the lock dropped the token, even for the same wallet", () => {
    // Before the lock: the session carries PLAY straight through.
    expect(playReadiness(game(), session(), unlockedWallet, NOW)).toEqual({ kind: "ready" });
    // After it: PlayGate has dropped the token, so unlocking the same wallet asks for a new challenge instead of
    // reusing the one minted before the lock — which is the re-prove a lock exists to force.
    expect(playReadiness(game(), null, unlockedWallet, NOW)).toEqual({ kind: "sign-in" });
  });
});

describe("PLAY with a live session", () => {
  it("goes straight through", () => {
    expect(playReadiness(game(), session(), unlockedWallet, NOW)).toEqual({ kind: "ready" });
  });

  it("matches the address case-insensitively, because hex is hex", () => {
    const upper = session({ address: ADDRESS.toUpperCase() });
    expect(playReadiness(game(), upper, unlockedWallet, NOW)).toEqual({ kind: "ready" });
  });
});

describe("PLAY when there is nothing to open", () => {
  it("refuses before asking for a signature when the owner's server is not answering", () => {
    for (const status of ["timeout", "invalid_response"] as const) {
      const readiness = playReadiness(game({ endpointStatus: status }), null, unlockedWallet, NOW);
      expect(readiness.kind).toBe("blocked");
      expect(launchTarget(game({ endpointStatus: status }))).toBeNull();
    }
  });

  it("refuses an endpoint that is not one a player can be sent to", () => {
    const readiness = playReadiness(game({ endpoint: null }), null, unlockedWallet, NOW);
    expect(readiness.kind).toBe("blocked");
  });

  it("refuses a runtime this build does not open", () => {
    const readiness = playReadiness(
      game({ hosting: "ultranet_hosted", hostingLabel: "UltraNet-hosted", endpoint: null }),
      null,
      unlockedWallet,
      NOW,
    );
    expect(readiness.kind).toBe("blocked");
    expect(readiness.kind === "blocked" ? readiness.reason : "").toContain("not open in this build");
  });

  it("still answers when the endpoint is merely unobserved, which is a playable state", () => {
    expect(launchTarget(game({ endpointStatus: "unknown" }))).toBe("https://game.example/play");
  });
});

describe("the wallet lock on a game page", () => {
  it("is offered while a key is unlocked, so the session can be ended where it lives", () => {
    expect(lockOfferable(unlockedWallet)).toBe(true);
  });

  it("is not offered once the wallet is locked, because there is no key left to wipe", () => {
    expect(lockOfferable(lockedWallet)).toBe(false);
  });

  it("is not offered when no wallet exists at all", () => {
    expect(lockOfferable(noWallet)).toBe(false);
  });

  it("leaves PLAY asking for the key after it has been used", () => {
    // What the page looks like either side of the press, from the same wallet: the control goes away with the
    // key, and PLAY is left asking for an unlock rather than launching on the session that just ended.
    expect(lockOfferable(unlockedWallet)).toBe(true);
    expect(playReadiness(game(), session(), lockedWallet, NOW)).toEqual({ kind: "unlock" });
    expect(lockOfferable(lockedWallet)).toBe(false);
  });
});

describe("what a failed PLAY says", () => {
  it("turns a refused challenge into something a player can act on", () => {
    const refused = new GamesApiError("the sign-in could not be verified", 401, "auth_failed");
    const message = playErrorMessage(refused);
    // The service's single answer for every bad challenge is not a sentence to show as-is: it names no cause
    // and offers no next step, so the page says what to do instead.
    expect(message).toContain("Try again");
    expect(message).not.toBe(refused.message);
  });

  it("passes a service message through when it is specific", () => {
    expect(playErrorMessage(new GamesApiError("Too many attempts.", 429, "auth_rate_limited"))).toBe(
      "Too many attempts.",
    );
  });

  it("falls back to a plain sentence for anything else", () => {
    expect(playErrorMessage(null)).toContain("not started");
    expect(playErrorMessage(new Error("offline"))).toBe("offline");
  });
});

/**
 * The one game this site runs itself. PLAY is a route change rather than a new tab, and no session is minted on the
 * game page: a token lives in memory, so it would be gone before the play page asked for a board. The play page
 * proves the wallet with the same challenge.
 */
describe("PLAY on a game this site runs", () => {
  const CATALOG_ID = "b32ac38661adf4ef7ed5c39213a03af1";

  function builtin(overrides: Partial<GameSummary> = {}): GameSummary {
    return game({
      gameId: CATALOG_ID,
      chainId: 1,
      hosting: "ultranet_hosted",
      hostingLabel: "UltraNet-hosted",
      endpoint: null,
      endpointStatus: "unknown",
      endpointCheckedAt: null,
      endpointSource: "unknown",
      ...overrides,
    });
  }

  it("resolves an internal path for the built-in listing", () => {
    expect(internalLaunchPath(builtin())).toBe(`/games/${CATALOG_ID}/play`);
    expect(playLaunch(builtin())).toEqual({ kind: "internal", path: `/games/${CATALOG_ID}/play` });
  });

  it("does not open the built-in runtime for a catalog game that is not in the table", () => {
    const other = builtin({ gameId: "9".repeat(32) });
    expect(internalLaunchPath(other)).toBeNull();
    expect(playLaunch(other)).toBeNull();
    const readiness = playReadiness(other, null, unlockedWallet, NOW);
    expect(readiness.kind).toBe("blocked");
    expect(readiness.kind === "blocked" ? readiness.reason : "").toContain("not open in this build");
  });

  it("keeps the owner's server as an external target, so the two are never confused", () => {
    expect(internalLaunchPath(game())).toBeNull();
    expect(playLaunch(game())).toEqual({ kind: "external", url: "https://game.example/play" });
  });

  it("still asks for a key it can sign with, before any route change", () => {
    expect(playReadiness(builtin(), null, noWallet, NOW)).toEqual({ kind: "unlock" });
    expect(playReadiness(builtin(), null, lockedWallet, NOW)).toEqual({ kind: "unlock" });
  });

  it("sends an unlocked wallet straight to the play page", () => {
    expect(playReadiness(builtin(), null, unlockedWallet, NOW)).toEqual({ kind: "ready" });
    // A session held on the game page is not carried across the route; the play page proves the wallet itself.
    const foreign = session({ address: OTHER_ADDRESS });
    expect(playReadiness(builtin(), foreign, unlockedWallet, NOW)).toEqual({ kind: "ready" });
  });
});
