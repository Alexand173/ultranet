import { describe, expect, it } from "vitest";

import {
  BUILTIN_GAMES,
  builtinGameForCatalogId,
  builtinGameForRegistryId,
  isRegistryGameId,
  prizeState,
  runtimePath,
  statusRowFor,
  verifierTargetGameId,
} from "@/lib/builtin-games";

/**
 * The one value Step 8 must not get wrong: a verifier filed under a catalog id is an approval nothing reads,
 * so the identity is pinned here the way `src/games/identity.rs` pins it on the service.
 */
describe("verifierTargetGameId", () => {
  it("files UltraGrid under its derived registry identity, not its catalog id", () => {
    expect(
      verifierTargetGameId({
        name: "UltraGrid",
        adapterRef: null,
        chainId: 1,
      }),
    ).toBe("7a358592d71c98b2d4682f4fda79ebbe");
  });

  it("pins the grid identity to the value the service derives", () => {
    const grid = BUILTIN_GAMES.find((entry) => entry.internal === "grid");
    expect(grid?.registryGameId).toBe("7a358592d71c98b2d4682f4fda79ebbe");
    expect(grid ? isRegistryGameId(grid.registryGameId) : false).toBe(true);
  });

  it("prefers adapter_ref over the label, so the mapping can become data-driven", () => {
    expect(
      verifierTargetGameId({
        name: "UltraGrid",
        adapterRef: "grid",
        chainId: 1,
      }),
    ).toBe("7a358592d71c98b2d4682f4fda79ebbe");
  });

  it("leaves an ordinary catalog game on its own id", () => {
    expect(
      verifierTargetGameId({
        name: "Someone else's game",
        adapterRef: null,
        chainId: 1,
      }),
    ).toBeNull();
  });

  it("files UltraChess under the runtime id its approvals are read by, and never under its listing", () => {
    // The service reads chess's approvals by `530bc94d…` (`approved_verifier_for("chess")`). The owner may now file
    // that package from either client — the phone or this portal — so both must name the same id. A row filed
    // under the catalog listing exists and authorises nothing, which is exactly what happened to this game once.
    const RUNTIME = "530bc94d06453de7d659cf0c5ca53487";
    const LISTING = "3ad5f0381149fa50cf608fa87c4e5b48";
    expect(builtinGameForRegistryId(RUNTIME)?.internal).toBe("chess");
    expect(verifierTargetGameId({ gameId: LISTING, name: "UltraChess", chainId: 3 })).toBe(RUNTIME);
    expect(
      verifierTargetGameId({ gameId: LISTING, name: "UltraChess", adapterRef: "chess", chainId: 3 }),
    ).toBe(RUNTIME);
    expect(verifierTargetGameId({ gameId: LISTING, adapterRef: "chess", chainId: 3 })).not.toBe(LISTING);
    // A name on its own is not an identity — the two spellings prove it — so a row carrying only a name refuses
    // rather than guessing which game the operator meant.
    expect(verifierTargetGameId({ name: "UltraChess", chainId: 3 })).toBeNull();
    expect(BUILTIN_GAMES.map((entry) => entry.internal)).toEqual(["grid", "chess"]);
  });

  /**
   * The catalog holds two spellings of this game's name, so the mapping resolves by id before it reads a label.
   *
   * `platform_games` carries `UltraChess` for the listing and `Ultra Chess` for its runtime. Matching on the label
   * left the listing a player reaches unmapped, which is how a submission ends up filed under the listing — the
   * row that exists and authorises nothing.
   */
  it("maps the chess listing by its catalog id, whichever spelling of the name the row carries", () => {
    const RUNTIME = "530bc94d06453de7d659cf0c5ca53487";
    const LISTING = "3ad5f0381149fa50cf608fa87c4e5b48";
    expect(verifierTargetGameId({ gameId: LISTING, name: "UltraChess", chainId: 3 })).toBe(RUNTIME);
    expect(verifierTargetGameId({ gameId: LISTING, name: "Ultra Chess", chainId: 3 })).toBe(RUNTIME);
    expect(verifierTargetGameId({ gameId: LISTING, name: "UltraChess", chainId: 1 })).toBeNull();
  });

  it("keeps the chess listing and the chess verifier identity apart", () => {
    const chess = BUILTIN_GAMES.find((entry) => entry.internal === "chess");
    expect(chess?.catalogGameId).toBe("3ad5f0381149fa50cf608fa87c4e5b48");
    expect(chess?.registryGameId).toBe("530bc94d06453de7d659cf0c5ca53487");
    expect(chess?.chainId).toBe(3);
    expect(chess?.registryGameId).not.toBe(chess?.catalogGameId);
  });

  it("refuses the chess mapping on the wrong chain, because the submission signs its chain", () => {
    expect(
      verifierTargetGameId({
        name: "UltraChess",
        adapterRef: "chess",
        chainId: 1,
      }),
    ).toBeNull();
    // Both built-in games are filed by the portal, because both runtimes look their approvals up by a derived id.
    expect(BUILTIN_GAMES.map((entry) => entry.internal)).toEqual(["grid", "chess"]);
    expect(BUILTIN_GAMES.filter((entry) => entry.verifierMapped).map((entry) => entry.internal)).toEqual([
      "grid",
      "chess",
    ]);
  });

  /**
   * The version 2 package both clients file, pinned against the phone's copy of it.
   *
   * `android-app/app/src/main/assets/games/chess-referee-v2.json` carries the declaration the phone submits:
   * `input_schema result/v2`, `version 2`, `module_hash 3ab9b9de…`. If these two drifted apart, an owner signing
   * from one client would file a package the other never proved — and the service would accept either.
   */
  it("ships the version 2 chess package both clients file", () => {
    const chess = BUILTIN_GAMES.find((entry) => entry.internal === "chess");
    expect(chess?.verifierDefaults).toEqual({
      fuel: 5_000_000,
      memoryPages: 16,
      maxInputBytes: 4_096,
      maxRunMs: 2_000,
      abiVersion: 1,
      inputSchema: "result/v2",
      outputSchema: "judgement/v1",
      moduleHash: "3ab9b9de5c50a80386bfa74272bc87186b5a6709c062ce9a087d35732a4ec44c",
    });
  });

  it("refuses the mapping on another chain, because the submission signs its chain", () => {
    expect(
      verifierTargetGameId({
        name: "UltraGrid",
        adapterRef: "grid",
        chainId: 3,
      }),
    ).toBeNull();
  });

  it("answers null for nothing, so a caller keeps the id it already had", () => {
    expect(verifierTargetGameId(null)).toBeNull();
    expect(verifierTargetGameId(undefined)).toBeNull();
  });

  it("never returns anything but a 32-character lowercase hex id", () => {
    for (const entry of BUILTIN_GAMES) {
      expect(isRegistryGameId(entry.registryGameId)).toBe(true);
    }
    expect(isRegistryGameId("7A358592D71C98B2D4682F4FDA79EBBE")).toBe(false);
    expect(isRegistryGameId("grid")).toBe(false);
  });
});

/**
 * The published listing and the engine's name, joined once. The catalog id is pinned because it is the id players'
 * links, bookmarks and the catalog page all use — a typo here would make a playable game unplayable without
 * breaking a single type.
 */
describe("the listing this site plays", () => {
  const CATALOG_ID = "b32ac38661adf4ef7ed5c39213a03af1";

  it("links the published UltraGrid listing to the engine identity, without renaming either", () => {
    const grid = builtinGameForCatalogId(CATALOG_ID);
    expect(grid?.internal).toBe("grid");
    expect(grid?.registryGameId).toBe("7a358592d71c98b2d4682f4fda79ebbe");
    expect(grid?.catalogGameId).toBe(CATALOG_ID);
    expect(grid?.chainId).toBe(1);
  });

  it("answers null for a game this site does not run", () => {
    expect(builtinGameForCatalogId("9".repeat(32))).toBeNull();
    expect(builtinGameForCatalogId("grid")).toBeNull();
    // The registry identity is not a listing: only catalog ids name a page.
    expect(builtinGameForCatalogId("7a358592d71c98b2d4682f4fda79ebbe")).toBeNull();
  });

  it("gives the play page's path for that listing and nothing else", () => {
    expect(runtimePath(CATALOG_ID)).toBe(`/games/${CATALOG_ID}/play`);
    expect(runtimePath("9".repeat(32))).toBeNull();
  });

  /**
   * Chess is on AppChain 3 and has its own listing, so the same two names have to resolve to it and no other. A
   * chess row under Grid's chain would file an approval where nothing reads it.
   */
  it("links the Ultra Chess listing to the chess engine identity on AppChain 3", () => {
    const CHESS_LISTING = "3ad5f0381149fa50cf608fa87c4e5b48";
    const chess = builtinGameForCatalogId(CHESS_LISTING);
    expect(chess?.internal).toBe("chess");
    expect(chess?.registryGameId).toBe("530bc94d06453de7d659cf0c5ca53487");
    expect(chess?.chainId).toBe(3);
    // The desktop client draws a chess board at that path, so the listing is playable here as well as on the phone.
    expect(runtimePath(CHESS_LISTING)).toBe(`/games/${CHESS_LISTING}/play`);
    // The two listings are different games, so neither resolves through the other.
    expect(builtinGameForCatalogId(CATALOG_ID)?.internal).toBe("grid");
    expect(builtinGameForCatalogId(CHESS_LISTING)?.internal).not.toBe("grid");
  });

  it("leaves UltraGrid playable, exactly as it was", () => {
    const grid = BUILTIN_GAMES.find((entry) => entry.internal === "grid");
    expect(grid?.playable).toBe(true);
    expect(grid?.registryGameId).toBe("7a358592d71c98b2d4682f4fda79ebbe");
    expect(grid?.catalogGameId).toBe(CATALOG_ID);
    expect(runtimePath(CATALOG_ID)).toBe(`/games/${CATALOG_ID}/play`);
  });
});

/**
 * Prizes are a payout fact, and the registry answers a different question.
 *
 * The two rows below are the production answers of 2027-01-02, verbatim. UltraGrid was paying out of its own pool
 * (`funded 500000`, `paid 30`) while `GET /api/games/verifiers/7a358592…` held only a `submitted`, never-approved
 * adapter row the service does not use — and the strip under the title read that as "Prizes not enabled yet".
 */
describe("prizeState", () => {
  const GRID = {
    game: "grid",
    chain_id: 1,
    pays: true,
    verifier_approved: true,
    verifier_matches_runtime: true,
  };
  const CHESS = {
    game: "chess",
    chain_id: 3,
    pays: true,
    verifier_approved: false,
    verifier_matches_runtime: false,
  };

  it("reads UltraGrid as paying although no module was approved for it", () => {
    // `verifier_approved` is true for the native engine: the proof is compiled into the service, so there is
    // nothing to approve and no module to name.
    expect(prizeState(GRID, null)).toEqual({ kind: "on", module: null });
  });

  it("reads UltraChess as held until an approved verifier names this build's engine", () => {
    expect(prizeState(CHESS, null)).toEqual({ kind: "held", because: "no_approval" });
  });

  it("says held, not off, when the approved module is not the one this build runs", () => {
    expect(prizeState({ ...CHESS, verifier_approved: true }, null)).toEqual({
      kind: "held",
      because: "module_mismatch",
    });
  });

  it("names the module only when the registry holds an approved one", () => {
    expect(prizeState(GRID, "3ab9b9de5c50a803")).toEqual({ kind: "on", module: "3ab9b9de5c50a803" });
  });

  it("says off only when the service itself says the game is not paying", () => {
    expect(prizeState({ ...GRID, pays: false }, null)).toEqual({ kind: "off" });
  });

  it("claims nothing when the service did not answer or the row carries no pays", () => {
    expect(prizeState(null, null)).toEqual({ kind: "unknown" });
    expect(prizeState({ game: "grid", chain_id: 1 }, null)).toEqual({ kind: "unknown" });
  });
});

describe("statusRowFor", () => {
  it("takes the row for this game on this chain, and never borrows another chain's answer", () => {
    const payload = {
      success: true,
      games: [
        { game: "grid", chain_id: 1, pays: true },
        { game: "chess", chain_id: 3, pays: true },
      ],
    };
    expect(statusRowFor(payload, "grid", 1)?.pays).toBe(true);
    expect(statusRowFor(payload, "chess", 3)?.pays).toBe(true);
    expect(statusRowFor(payload, "grid", 3)).toBeNull();
  });

  it("answers null for anything it cannot read, so the caller claims nothing", () => {
    expect(statusRowFor(null, "grid", 1)).toBeNull();
    expect(statusRowFor({}, "grid", 1)).toBeNull();
    expect(statusRowFor({ games: "nope" }, "grid", 1)).toBeNull();
  });
});
