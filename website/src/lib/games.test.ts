import { afterEach, describe, expect, it, vi } from "vitest";
import {
  COLLECTIONS,
  FEATURED_LIMIT,
  GAMES_REQUEST_TIMEOUT_MS,
  RECENT_DAYS,
  activeFilterCount,
  applyFilters,
  catalogEconomicsSummary,
  coverSeed,
  emptyFilters,
  endpointLaunchable,
  endpointStatusLabel,
  featuredGames,
  fetchGameCatalog,
  filterGames,
  formatPublishedDate,
  inCollection,
  normalizeEconomics,
  normalizeGame,
  sortByNewest,
  tokenLabel,
} from "@/lib/games";
import type { GameSummary } from "@/lib/games.types";

const ID = "0123456789abcdef0123456789abcdef";

function game(overrides: Partial<GameSummary> = {}): GameSummary {
  return {
    gameId: ID,
    chainId: 1,
    name: "Sky Racers",
    description: "Race a paper plane.",
    category: "racing",
    categoryLabel: "Racing",
    hosting: "ultranet_hosted",
    hostingLabel: "UltraNet-hosted",
    token: "none",
    tokenLabel: "Free to play",
    endpoint: null,
    resultsVerified: false,
    publishedAt: 1_700_000_000,
    endpointStatus: "unknown",
    endpointCheckedAt: null,
    endpointSource: "unknown",
    runtime: null,
    ...overrides,
  };
}

const OFF = { entryPaymentsEnabled: false, rewardsEnabled: false };

function raw(overrides: Record<string, unknown> = {}) {
  return {
    game_id: ID,
    chain_id: 1,
    name: "Sky Racers",
    description: "Race a paper plane.",
    category: "racing",
    hosting_model: "ultranet_hosted",
    token_model: "none",
    endpoint: null,
    results_verified: false,
    published_at: 1_700_000_000,
    ...overrides,
  };
}

describe("normalizeGame", () => {
  it("keeps a well formed row", () => {
    const parsed = normalizeGame(raw(), OFF);
    expect(parsed).not.toBeNull();
    expect(parsed?.gameId).toBe(ID);
    expect(parsed?.name).toBe("Sky Racers");
    expect(parsed?.categoryLabel).toBe("Racing");
    expect(parsed?.hostingLabel).toBe("UltraNet-hosted");
    expect(parsed?.tokenLabel).toBe("Free to play");
  });

  it("refuses to invent a game from a broken row", () => {
    // A catalog that shows a placeholder entry is worse than one with one fewer entry.
    expect(normalizeGame(raw({ game_id: "not-an-id" }), OFF)).toBeNull();
    expect(normalizeGame(raw({ game_id: ID.toUpperCase() }), OFF)).toBeNull();
    expect(normalizeGame(raw({ name: "   " }), OFF)).toBeNull();
    expect(normalizeGame(raw({ name: undefined }), OFF)).toBeNull();
    expect(normalizeGame(null, OFF)).toBeNull();
    expect(normalizeGame("game", OFF)).toBeNull();
  });

  it("carries an unknown enum as unknown instead of guessing", () => {
    const parsed = normalizeGame(raw({ hosting_model: "peer_hosted", token_model: "loot_box" }), OFF);
    expect(parsed?.hosting).toBe("unknown");
    expect(parsed?.hostingLabel).toBe("Hosting unavailable");
    expect(parsed?.token).toBe("unknown");
    expect(parsed?.tokenLabel).toBe("ULTRA usage not reported");
  });

  it("only shows an endpoint for a game that runs on its owner's server", () => {
    const hosted = normalizeGame(raw({ endpoint: "https://games.example.com" }), OFF);
    expect(hosted?.endpoint).toBeNull();
    const ownerHosted = normalizeGame(raw({ hosting_model: "owner_hosted", endpoint: "https://games.example.com" }), OFF);
    expect(ownerHosted?.endpoint).toBe("https://games.example.com");
    // and never a non-https one, nor anything that is not a string
    expect(normalizeGame(raw({ hosting_model: "owner_hosted", endpoint: "http://games.example.com" }), OFF)?.endpoint).toBeNull();
    expect(normalizeGame(raw({ hosting_model: "owner_hosted", endpoint: 7 }), OFF)?.endpoint).toBeNull();
  });
});

describe("normalizeEconomics", () => {
  it("treats an absent or malformed answer as nothing enabled", () => {
    // Fail-closed: a missing flag must never be read as "enabled".
    expect(normalizeEconomics(undefined)).toEqual(OFF);
    expect(normalizeEconomics({})).toEqual(OFF);
    expect(normalizeEconomics({ entry_payments_enabled: "true", rewards_enabled: 1 })).toEqual(OFF);
    expect(normalizeEconomics({ entry_payments_enabled: true, rewards_enabled: true })).toEqual({
      entryPaymentsEnabled: true,
      rewardsEnabled: true,
    });
  });
});

describe("tokenLabel", () => {
  it("separates a declared model from an enabled one", () => {
    expect(tokenLabel("entry", OFF)).toContain("not enabled");
    expect(tokenLabel("reward", OFF)).toContain("not enabled");
    expect(tokenLabel("entry_and_reward", OFF)).toContain("not enabled");
    expect(tokenLabel("entry", { entryPaymentsEnabled: true, rewardsEnabled: false })).toBe("ULTRA entry payment");
    expect(tokenLabel("reward", { entryPaymentsEnabled: false, rewardsEnabled: true })).toBe("ULTRA rewards for verified wins");
    expect(tokenLabel("none", { entryPaymentsEnabled: true, rewardsEnabled: true })).toBe("Free to play");
  });
});

describe("filterGames", () => {
  const games = [
    game({ gameId: "a".repeat(32), name: "Sky Racers", category: "racing", description: "Paper planes" }),
    game({ gameId: "b".repeat(32), name: "Grid Master", category: "puzzle", description: "Solve the grid" }),
    game({ gameId: "c".repeat(32), name: "Chess Prime", category: "board", description: "Classic, random, anti" }),
  ];

  it("matches a name or a description, case-insensitively", () => {
    expect(filterGames(games, "all", "grid").map((entry) => entry.name)).toEqual(["Grid Master"]);
    expect(filterGames(games, "all", "GRID").map((entry) => entry.name)).toEqual(["Grid Master"]);
    expect(filterGames(games, "all", "paper").map((entry) => entry.name)).toEqual(["Sky Racers"]);
  });

  it("invents nothing when nothing matches", () => {
    expect(filterGames(games, "all", "racing game about boats")).toEqual([]);
  });

  it("combines a category with a search", () => {
    expect(filterGames(games, "puzzle", "grid")).toHaveLength(1);
    expect(filterGames(games, "board", "grid")).toHaveLength(0);
    expect(filterGames(games, "all", "")).toHaveLength(3);
  });
});

describe("sortByNewest", () => {
  it("orders by publication date, newest first, without mutating the input", () => {
    const input = [game({ gameId: "a".repeat(32), publishedAt: 10 }), game({ gameId: "b".repeat(32), publishedAt: 30 })];
    const sorted = sortByNewest(input);
    expect(sorted.map((entry) => entry.publishedAt)).toEqual([30, 10]);
    expect(input.map((entry) => entry.publishedAt)).toEqual([10, 30]);
  });
});

describe("catalogEconomicsSummary", () => {
  it("states what the deployment actually does", () => {
    expect(catalogEconomicsSummary(OFF)).toBe("No ULTRA entry payments or catalog rewards are enabled on this deployment.");
    expect(catalogEconomicsSummary({ entryPaymentsEnabled: true, rewardsEnabled: true })).toBe("Entry payments and rewards are enabled.");
  });
});

describe("endpoint status", () => {
  it("carries the service's observation rather than assuming health", () => {
    // A registered endpoint nobody has asked about is `unknown`, not healthy.
    expect(normalizeGame(raw({ endpoint: "https://games.example.com" }), OFF)?.endpointStatus).toBe("unknown");

    const observed = normalizeGame(
      raw({
        hosting_model: "owner_hosted",
        endpoint: "https://games.example.com",
        endpoint_status: "timeout",
        endpoint_checked_at: 1_700_000_500,
        endpoint_source: "probe",
      }),
      OFF,
    );
    expect(observed?.endpointStatus).toBe("timeout");
    expect(observed?.endpointCheckedAt).toBe(1_700_000_500);
    expect(observed?.endpointSource).toBe("probe");
  });

  it("refuses to read an unrecognised status as healthy", () => {
    // A value from a newer service, a typo, or a missing field: none of them is evidence of health.
    expect(normalizeGame(raw({ endpoint_status: "probably_fine" }), OFF)?.endpointStatus).toBe("unknown");
    expect(normalizeGame(raw({ endpoint_source: "someone" }), OFF)?.endpointSource).toBe("unknown");
    // And a negative or fractional timestamp is not a time.
    expect(normalizeGame(raw({ endpoint_checked_at: -5 }), OFF)?.endpointCheckedAt).toBeNull();
  });

  it("offers a launch only where one would go somewhere", () => {
    expect(endpointLaunchable("healthy")).toBe(true);
    expect(endpointLaunchable("unknown")).toBe(true);
    expect(endpointLaunchable("unavailable")).toBe(false);
    expect(endpointLaunchable("timeout")).toBe(false);
    expect(endpointLaunchable("invalid_response")).toBe(false);
  });

  it("names each state, including the one nobody has checked", () => {
    expect(endpointStatusLabel("healthy")).toBe("Answering");
    expect(endpointStatusLabel("unknown")).toBe("Not checked yet");
    expect(endpointStatusLabel("timeout")).toBe("No answer in time");
    expect(endpointStatusLabel("invalid_response")).toBe("Answered, but not to this protocol");
    expect(endpointStatusLabel("unavailable")).toBe("Not answering");
  });
});

const DAY = 86_400;
const NOW = 1_700_000_000;

function row(overrides: Partial<GameSummary> = {}): GameSummary {
  return game(overrides);
}

describe("featured selection", () => {
  it("takes one newest game per genre, then the newest remaining, without duplicates", () => {
    const games = [
      row({ gameId: "a".repeat(32), name: "Puzzle New", category: "puzzle", publishedAt: NOW - 10 }),
      row({ gameId: "b".repeat(32), name: "Puzzle Old", category: "puzzle", publishedAt: NOW - 900 }),
      row({ gameId: "c".repeat(32), name: "Board New", category: "board", publishedAt: NOW - 50 }),
      row({ gameId: "d".repeat(32), name: "Racing New", category: "racing", publishedAt: NOW - 80 }),
      row({ gameId: "e".repeat(32), name: "Casual Mid", category: "casual", publishedAt: NOW - 400 }),
    ];
    const featured = featuredGames(games);
    // One per genre first: the newest of each, in publication order.
    expect(featured.map((entry) => entry.name)).toEqual([
      "Puzzle New",
      "Board New",
      "Racing New",
      "Casual Mid",
      // Then the next-newest that is not already there: the older puzzle.
      "Puzzle Old",
    ]);
    // The rule is an order over real fields, so nothing is invented and nothing repeats.
    expect(new Set(featured.map((entry) => entry.gameId)).size).toBe(featured.length);
  });

  it("never exceeds the stated cap", () => {
    const games = Array.from({ length: 12 }, (_, index) =>
      row({
        gameId: index.toString(16).padStart(32, "0"),
        name: `Game ${index}`,
        category: ["puzzle", "board", "racing", "card"][index % 4],
        publishedAt: NOW - index * 10,
      }),
    );
    expect(featuredGames(games).length).toBe(FEATURED_LIMIT);
    expect(featuredGames([], 6)).toEqual([]);
  });
});

describe("collections and filters", () => {
  const games = [
    row({ gameId: "1".repeat(32), name: "Free Grid", category: "puzzle", token: "none", hosting: "ultranet_hosted", publishedAt: NOW - 2 * DAY }),
    row({ gameId: "2".repeat(32), name: "Owner Grid", category: "puzzle", token: "none", hosting: "owner_hosted", publishedAt: NOW - 300 * DAY }),
    row({ gameId: "3".repeat(32), name: "Entry Chess", category: "board", token: "entry", hosting: "ultranet_hosted", publishedAt: NOW - 5 * DAY }),
    row({ gameId: "4".repeat(32), name: "Reward Racer", category: "racing", token: "reward", hosting: "owner_hosted", publishedAt: NOW - 900 }), 
    row({ gameId: "5".repeat(32), name: "Both Cards", category: "card", token: "entry_and_reward", hosting: "ultranet_hosted", publishedAt: NOW - 400 }),
  ];
  const filtered = (overrides: Partial<ReturnType<typeof emptyFilters>> = {}) =>
    applyFilters(games, { ...emptyFilters(), ...overrides }, NOW).map((entry) => entry.name);

  it("selects each collection from its own field", () => {
    expect(filtered({ collection: "recent" })).toEqual(["Free Grid", "Entry Chess", "Reward Racer", "Both Cards"]);
    expect(filtered({ collection: "owner_hosted" })).toEqual(["Owner Grid", "Reward Racer"]);
    expect(filtered({ collection: "free" })).toEqual(["Free Grid", "Owner Grid"]);
    // Verified is a field, and none of these fixtures is verified.
    expect(filtered({ collection: "verified" })).toEqual([]);
  });

  it("filters hosting, utility, verification and recency without inferring any of them", () => {
    expect(filtered({ hosting: "owner_hosted" })).toEqual(["Owner Grid", "Reward Racer"]);
    expect(filtered({ freeToPlay: true })).toEqual(["Free Grid", "Owner Grid"]);
    // Entry includes the combined model, and rewards includes it too: both are declared.
    expect(filtered({ entry: true })).toEqual(["Entry Chess", "Both Cards"]);
    expect(filtered({ rewards: true })).toEqual(["Reward Racer", "Both Cards"]);
    expect(filtered({ verified: true })).toEqual([]);
    // Recency is a stated window, not a top-N cut.
    expect(filtered({ recent: true })).toEqual(["Free Grid", "Entry Chess", "Reward Racer", "Both Cards"]);
  });

  it("combines filters and search, and matches the description as well as the name", () => {
    expect(filtered({ category: "puzzle", hosting: "owner_hosted" })).toEqual(["Owner Grid"]);
    expect(filtered({ search: "racer" })).toEqual(["Reward Racer"]);
    expect(filtered({ search: "PAPER PLANE" })).toHaveLength(games.length);
    expect(filtered({ category: "puzzle", freeToPlay: true, hosting: "owner_hosted", search: "nothing here" })).toEqual([]);
  });

  it("counts only the constraints that are actually narrowing", () => {
    expect(activeFilterCount(emptyFilters())).toBe(0);
    expect(activeFilterCount({ ...emptyFilters(), category: "puzzle", freeToPlay: true })).toBe(2);
    expect(activeFilterCount({ ...emptyFilters(), search: "  " })).toBe(0);
    expect(activeFilterCount({ ...emptyFilters(), search: "x", recent: true, hosting: "owner_hosted" })).toBe(3);
  });

  it("treats the recency boundary as a window over published_at", () => {
    const exactly = row({ publishedAt: NOW - RECENT_DAYS * DAY });
    const justOutside = row({ publishedAt: NOW - (RECENT_DAYS * DAY + 1) });
    expect(inCollection(exactly, "recent", NOW)).toBe(true);
    expect(inCollection(justOutside, "recent", NOW)).toBe(false);
    // A draft with no publication date is in no collection that depends on one.
    expect(inCollection(row({ publishedAt: null }), "recent", NOW)).toBe(false);
    expect(COLLECTIONS.map((entry) => entry.id)).toEqual(["all", "recent", "verified", "owner_hosted", "free"]);
  });
});

describe("cover art and dates", () => {
  it("seeds a distinct, stable cover per game", () => {
    const first = coverSeed("0123456789abcdef0123456789abcdef");
    expect(first).toBe(coverSeed("0123456789abcdef0123456789abcdef"));
    expect(first).not.toBe(coverSeed("fedcba9876543210fedcba9876543210"));
    for (const id of ["a".repeat(32), "b".repeat(32), "0".repeat(32), "f".repeat(32)]) {
      expect(coverSeed(id)).toBeGreaterThanOrEqual(0);
      expect(coverSeed(id)).toBeLessThan(2 ** 32);
    }
  });

  it("prints a publication date a reader can check", () => {
    expect(formatPublishedDate(null)).toBe("Unpublished");
    expect(formatPublishedDate(1_700_000_000)).toMatch(/2023/);
  });
});

describe("an endpoint is a link a player follows", () => {
  it("keeps only an https address with a host and no credentials", () => {
    const owner = { hosting_model: "owner_hosted" };
    const kept = normalizeGame(raw({ ...owner, endpoint: "https://play.example.com/game" }), OFF);
    expect(kept?.endpoint).toBe("https://play.example.com/game");
    for (const endpoint of [
      "https://user:pass@play.example.com",
      "https://",
      "http://play.example.com",
      "javascript:alert(1)",
      "//play.example.com",
      "play.example.com",
      `https://play.example.com/${"a".repeat(300)}`,
    ]) {
      expect(normalizeGame(raw({ ...owner, endpoint }), OFF)?.endpoint, endpoint).toBeNull();
    }
  });
});

describe("a catalog read that cannot be trusted", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });

  function respond(body: unknown, status = 200) {
    vi.stubGlobal("fetch", async () =>
      new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json" } }),
    );
  }

  it("accepts a genuinely empty catalog as empty", async () => {
    respond({ success: true, games: [], economics: {} });
    await expect(fetchGameCatalog()).resolves.toMatchObject({ games: [] });
  });

  it("refuses a body with no games array rather than calling it an empty catalog", async () => {
    // "No games are published yet" is a statement about the marketplace. It may not be made from a body
    // this client could not read.
    for (const body of [{ success: true }, { success: true, games: "x" }, { success: true, games: null }]) {
      respond(body);
      await expect(fetchGameCatalog()).rejects.toMatchObject({ status: 502 });
    }
  });

  it("refuses a catalog whose rows arrived but none could be read", async () => {
    respond({ success: true, games: [{ game_id: "not-an-id" }, { name: "" }], economics: {} });
    await expect(fetchGameCatalog()).rejects.toMatchObject({ status: 502 });
  });

  it("reports a read that does not answer instead of loading forever", async () => {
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
    const pending = fetchGameCatalog();
    const settled = expect(pending).rejects.toMatchObject({ status: 504 });
    await vi.advanceTimersByTimeAsync(GAMES_REQUEST_TIMEOUT_MS + 10);
    await settled;
  });

  it("does not turn the caller's own cancellation into a timeout", async () => {
    // Unmounting the page aborts the request; that is not evidence about the service, so it must not be
    // reported with the timeout's status.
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
    const controller = new AbortController();
    const pending = fetchGameCatalog(controller.signal);
    controller.abort();
    const settled = await pending.catch((caught: unknown) => caught);
    expect(settled).toBeInstanceOf(Error);
    expect((settled as { status?: number }).status).not.toBe(504);
  });
});
