import { describe, expect, it } from "vitest";

import {
  BUILTIN_GAMES,
  builtinGameForCatalogId,
  builtinGameForRegistryId,
  isRegistryGameId,
  runtimePath,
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

  it("resolves UltraChess by its runtime registry identity, without filing an approval for it", () => {
    // The service reads chess's approvals by `530bc94d…` (`approved_verifier_for("chess")`), and the owner files
    // them under that id with `p32-chess-submit.py`. This site's portal files Grid's alone: a chess submission
    // through Step 8 would write a row nothing reads, so it answers `null` instead of a plausible id.
    expect(builtinGameForRegistryId("530bc94d06453de7d659cf0c5ca53487")?.internal).toBe("chess");
    expect(
      verifierTargetGameId({
        name: "UltraChess",
        adapterRef: null,
        chainId: 3,
      }),
    ).toBeNull();
    expect(
      verifierTargetGameId({
        name: "UltraChess",
        adapterRef: "chess",
        chainId: 3,
      }),
    ).toBeNull();
    expect(BUILTIN_GAMES.map((entry) => entry.internal)).toEqual(["grid", "chess"]);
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
    // Chess is a built-in *page* this site plays, but not a verifier the portal files: those are two different
    // claims, and the second one is still Grid's alone.
    expect(BUILTIN_GAMES.map((entry) => entry.internal)).toEqual(["grid", "chess"]);
    expect(BUILTIN_GAMES.filter((entry) => entry.verifierMapped).map((entry) => entry.internal)).toEqual(["grid"]);
  });

  it("ships the declaration the chess package was proved against", () => {
    const chess = BUILTIN_GAMES.find((entry) => entry.internal === "chess");
    expect(chess?.verifierDefaults).toEqual({
      fuel: 5_000_000,
      memoryPages: 16,
      maxInputBytes: 4_096,
      maxRunMs: 2_000,
      abiVersion: 1,
      inputSchema: "result/v1",
      outputSchema: "judgement/v1",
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
