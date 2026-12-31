import { describe, expect, it } from "vitest";
import { normalizeGame, runtimeRewardAbsence, runtimeRewardLabel, runtimeRewardTerms } from "@/lib/games";
import type { GameEconomics, GameRuntimeStatus } from "@/lib/games.types";

/**
 * A listing states what the catalog declares; its runtime states what is running. These tests pin the second
 * half, because reading only the first is exactly how a paying, natively verified game came to be published as
 * "free to play, not independently verified, cannot earn rewards".
 */

const LISTING = "b32ac38661adf4ef7ed5c39213a03af1";
const RUNTIME = "7a358592d71c98b2d4682f4fda79ebbe";
const ECONOMICS: GameEconomics = { entryPaymentsEnabled: false, rewardsEnabled: false };

function listing(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    game_id: LISTING,
    chain_id: 1,
    name: "UltraGrid",
    description: "A competitive game creating grid in the shortest way",
    category: "other",
    hosting_model: "ultranet_hosted",
    token_model: "none",
    // The listing's own declaration, which is what the page used to render.
    results_verified: false,
    published_at: 1_797_073_166,
    endpoint_status: "unknown",
    endpoint_checked_at: null,
    endpoint_source: null,
    ...overrides,
  };
}

function runtime(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    game_id: RUNTIME,
    game: "grid",
    unit: "a completed 10-board set",
    chain_id: 1,
    verification: "native",
    verified: true,
    // The service composes the sentence; the page prints it as it arrives.
    terms:
      "30 base units for an eligible win (a completed 10-board set), up to 1 per player and 500 per game per UTC day.",
    rewards: {
      enabled: true,
      units: 30,
      eligible: "win",
      per_player_per_day: 1,
      per_game_per_day: 500,
      policy_version: 1,
      source: "policy",
    },
    pool: { game_id: RUNTIME, funded: 500_000, reserved: 0, paid: 0, available: 500_000 },
    ...overrides,
  };
}

describe("a listing's runtime", () => {
  it("is read as its own object and keeps the runtime id, not the listing id", () => {
    const game = normalizeGame(listing({ runtime: runtime() }), ECONOMICS);
    expect(game?.runtime).not.toBeNull();
    expect(game?.runtime?.gameId).toBe(RUNTIME);
    expect(game?.runtime?.gameId).not.toBe(game?.gameId);
    expect(game?.runtime?.verification).toBe("native");
    expect(game?.runtime?.verified).toBe(true);
    expect(game?.runtime?.rewards.units).toBe(30);
    expect(game?.runtime?.pool?.available).toBe(500_000);
  });

  it("replaces the declared ULTRA wording with the runtime's own state", () => {
    const game = normalizeGame(listing({ runtime: runtime() }), ECONOMICS);
    // The listing declares `token_model: none`; the runtime is what pays.
    expect(game?.token).toBe("none");
    expect(game?.tokenLabel).toContain("30 base units");
    expect(game?.tokenLabel).not.toBe("Free to play");
  });

  it("falls back to the declared model for a game this deployment does not run", () => {
    const game = normalizeGame(listing(), ECONOMICS);
    expect(game?.runtime).toBeNull();
    expect(game?.tokenLabel).toBe("Free to play");
  });

  it("drops a runtime it cannot read rather than half-trusting it", () => {
    const broken = runtime({ rewards: { enabled: true, source: "policy" } });
    const game = normalizeGame(listing({ runtime: broken }), ECONOMICS);
    expect(game?.runtime).toBeNull();
    expect(game?.tokenLabel).toBe("Free to play");
  });
});

describe("the reward copy", () => {
  it("prints the sentence the service composed, and composes the same one without it", () => {
    const status = normalizeGame(listing({ runtime: runtime() }), ECONOMICS)?.runtime as GameRuntimeStatus;
    // The page prints the service's own sentence, so the website and the phone cannot word one policy differently.
    expect(status.terms).toContain("30 base units");
    expect(status.terms).toContain("1 per player");
    expect(status.terms).toContain("500 per game");
    expect(status.terms).toContain("10-board set");
    // Against a service build that predates the field, the page composes the same sentence from `runtime.unit`,
    // which is the whole point of the noun travelling with the data.
    expect(runtimeRewardTerms({ ...status, terms: null })).toBe(status.terms);
  });

  it("keeps the game's own noun, so no page needs a label table", () => {
    const grid = normalizeGame(listing({ runtime: runtime() }), ECONOMICS)?.runtime;
    const chess = normalizeGame(
      listing({
        game_id: "3ad5f0381149fa50cf608fa87c4e5b48",
        runtime: runtime({ game: "chess", unit: "an eligible result", verification: "adapter" }),
      }),
      ECONOMICS,
    )?.runtime;
    expect(grid?.game).toBe("grid");
    expect(grid?.unit).toBe("a completed 10-board set");
    expect(chess?.game).toBe("chess");
    expect(chess?.unit).toBe("an eligible result");
  });

  it("drops a runtime that arrives without its game or its unit", () => {
    for (const missing of [{ game: undefined }, { unit: undefined }, { game: "" }, { unit: "  " }]) {
      const game = normalizeGame(listing({ runtime: runtime(missing) }), ECONOMICS);
      expect(game?.runtime).toBeNull();
      expect(game?.tokenLabel).toBe("Free to play");
    }
  });

  it("says nothing about terms when no approved policy exists", () => {
    const status = {
      gameId: RUNTIME,
      game: "grid",
      unit: "a completed 10-board set",
      terms: null,
      chainId: 1,
      verification: "native" as const,
      verified: true,
      rewards: {
        enabled: false,
        units: 0,
        eligible: "",
        perPlayerPerDay: 0,
        perGamePerDay: 0,
        policyVersion: null,
        source: "platform" as const,
      },
      pool: null,
    };
    expect(runtimeRewardTerms(status)).toBeNull();
    expect(runtimeRewardLabel(status)).toContain("not enabled");
    expect(runtimeRewardLabel(status)).not.toContain("base units");
  });

  it("reports a declared-but-disabled reward rail as disabled, never as paying", () => {
    const status = {
      gameId: RUNTIME,
      game: "grid",
      unit: "a completed 10-board set",
      terms: null,
      chainId: 1,
      verification: "native" as const,
      verified: true,
      rewards: {
        enabled: false,
        units: 30,
        eligible: "win",
        perPlayerPerDay: 1,
        perGamePerDay: 500,
        policyVersion: 1,
        source: "policy" as const,
      },
      pool: null,
    };
    expect(runtimeRewardLabel(status)).toContain("disabled on this deployment");
    expect(runtimeRewardLabel(status)).not.toContain("base units per eligible result");
    expect(runtimeRewardTerms(status)).toBeNull();
  });

  it("says a declared-but-disabled rail is switched off, not that no policy exists", () => {
    // The state a rollback leaves behind: the policy row still exists, the game's flag is off. Saying "no policy is
    // published" here would be false, and it is the sentence a player would read while the pool is still funded.
    const declared = {
      gameId: RUNTIME,
      game: "grid",
      unit: "a completed 10-board set",
      terms: null,
      chainId: 1,
      verification: "native" as const,
      verified: true,
      rewards: {
        enabled: false,
        units: 30,
        eligible: "win",
        perPlayerPerDay: 1,
        perGamePerDay: 500,
        policyVersion: 1,
        source: "policy" as const,
      },
      pool: null,
    };
    expect(runtimeRewardAbsence(declared)).toContain("disabled on this deployment");
    expect(runtimeRewardAbsence(declared)).not.toContain("No approved reward policy");
  });

  it("says no policy is published when the runtime has none", () => {
    const none = {
      gameId: RUNTIME,
      game: "grid",
      unit: "a completed 10-board set",
      terms: null,
      chainId: 1,
      verification: "native" as const,
      verified: true,
      rewards: {
        enabled: false,
        units: 0,
        eligible: "",
        perPlayerPerDay: 0,
        perGamePerDay: 0,
        policyVersion: null,
        source: "platform" as const,
      },
      pool: null,
    };
    expect(runtimeRewardAbsence(none)).toContain("No approved reward policy");
  });
});
