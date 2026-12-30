/**
 * Built-in games, and the identity a verifier for one is filed under.
 *
 * A game has two names and they are not interchangeable. The **catalog id** (`platform_games.game_id`, e.g.
 * `b32ac386…`) names a listing in the catalog. A built-in game's **registry identity** is derived on the
 * service from its internal name — `src/games/identity.rs`: the first 16 bytes of
 * `SHA3-256("UltraNet/registry-game-id/v1" ‖ "grid")` — because `wins.game`, `grid_boards` and every checkpoint
 * and day root use the short name `"grid"`, which is four characters and cannot be a registry id.
 *
 * Step 8 submits and reads verifiers against that registry identity, so an approval lands where the checkpoint
 * code looks for it (`registry_game_id("grid")`) and where the grid producer looks for it
 * (`approved_verifier_for(GRID_REGISTRY_ID)`). Filed under a catalog id, the approval would exist and nothing
 * would ever read it.
 *
 * The mapping lives here rather than on the server because the service already accepts any 32-hex registry id
 * for a verifier: `submit_verifier` validates the shape, the limits, the vectors and the proof, not the catalog.
 * `adapter_ref` wins when a catalog row carries it, which makes the mapping data-driven; the label is the
 * fallback until then, which is why it lives in this one file and is pinned by a test.
 */

export interface BuiltinGame {
  /** The service's internal name — `GAME_GRID` in `src/games/rules.rs`. */
  readonly internal: string;
  /** The catalog label, used only while the row carries no `adapter_ref`. Labels are not identities. */
  readonly label: string;
  /** `GRID_REGISTRY_ID` in `src/games/identity.rs`, verbatim. */
  readonly registryGameId: string;
  /** The chain that game's policy names, so a row on another chain never resolves to it. */
  readonly chainId: number;
  /**
   * The listing this built-in game was published under. It is a catalog id, so it is not an identity: the row may
   * come and go, and the game is still `internal`. Used only to recognise the published page as one this site plays.
   */
  readonly catalogGameId: string;
  /**
   * Whether this site plays the game at `/games/<catalog id>/play`.
   *
   * Both built-in games do now: `BuiltinGamePlay` sends a chess listing to `ChessPlay`, so chess has a board here
   * as well as on the phone. A game listed without this flag would open a board this site cannot draw.
   */
  readonly playable: boolean;
  /**
   * The declaration the game's verifier package was proved against, so Step 8 starts on those numbers rather
   * than on generic ones. Absent where the shipped row's values are not known here.
   */
  readonly verifierDefaults?: {
    readonly fuel: number;
    readonly memoryPages: number;
    readonly maxInputBytes: number;
    readonly maxRunMs: number;
    readonly abiVersion: number;
    readonly inputSchema: string;
    readonly outputSchema: string;
  };
  /**
   * Whether a verifier approval is filed under `registryGameId` by this site's portal.
   *
   * Grid's is: its producer looks the approval up by that id. Chess's is not, and this stays `false` until that is
   * decided on purpose — a listing whose page this site plays is not the same claim as an approval it files, and
   * `verifierTargetGameId` answering chess's registry id would file one nobody reads.
   */
  readonly verifierMapped: boolean;
}

export const BUILTIN_GAMES: readonly BuiltinGame[] = [
  {
    internal: "grid",
    label: "UltraGrid",
    registryGameId: "7a358592d71c98b2d4682f4fda79ebbe",
    chainId: 1,
    catalogGameId: "b32ac38661adf4ef7ed5c39213a03af1",
    playable: true,
    verifierMapped: true,
  },
  {
    // Two identities, one game. The catalog id names the listing; the registry id is what
    // `identity::registry_game_id("chess")` derives and what `approved_verifier_for("chess")` looks up, so a
    // verifier filed under the listing would exist and nothing would ever read it.
    internal: "chess",
    // `CHESS_LISTING_ID` names the same listing; the link between them is the one identity link the service makes
    // (`link_chess_identity`), and a listing no row links stays an ordinary catalog game.
    label: "Ultra Chess",
    // `CHESS_REGISTRY_ID` in `src/games/identity.rs`, verbatim. Chess is on AppChain 3, which is why its chain is 3
    // and not Grid's 1: a verifier submitted for it is filed on the chain its receipts are anchored to.
    registryGameId: "530bc94d06453de7d659cf0c5ca53487",
    chainId: 3,
    catalogGameId: "3ad5f0381149fa50cf608fa87c4e5b48",
    playable: true,
    verifierDefaults: {
      fuel: 5_000_000,
      memoryPages: 16,
      maxInputBytes: 4_096,
      maxRunMs: 2_000,
      abiVersion: 1,
      inputSchema: "result/v1",
      outputSchema: "judgement/v1",
    },
    verifierMapped: false,
  },
];

/**
 * The built-in game a catalog listing belongs to, or `null` for an ordinary catalog game.
 *
 * This is the second place the two names meet: a listing is one game, and a game here is played by this site rather
 * than on its owner's server. Nothing is inferred — an id that is not in the table is a catalog game.
 */
export function builtinGameForCatalogId(gameId: string): BuiltinGame | null {
  return BUILTIN_GAMES.find((entry) => entry.catalogGameId === gameId) ?? null;
}

/** The built-in game a verifier's `game_id` names, or `null` when no entry carries it. */
export function builtinGameForRegistryId(id: string): BuiltinGame | null {
  return BUILTIN_GAMES.find((entry) => entry.registryGameId === id) ?? null;
}

/**
 * Where this site plays that built-in game, or `null` when it does not play it.
 *
 * A path rather than a URL: the game runs on this origin, behind this site's own session, so a player is never sent
 * anywhere else to play it.
 */
export function runtimePath(gameId: string): string | null {
  const game = builtinGameForCatalogId(gameId);
  return game === null || !game.playable ? null : `/games/${gameId}/play`;
}

/** The catalog fields this decision needs. `CatalogGameRecord` satisfies it. */
export interface VerifierTargetGame {
  readonly name?: string | null;
  readonly adapterRef?: string | null;
  readonly chainId?: number | null;
}

/**
 * The id a verifier for `game` is filed under, or `null` when the game is an ordinary catalog game.
 *
 * A submission signs its `chain_id`, so a chain mismatch returns `null` instead of a registry identity: a proof
 * for the wrong chain is worse than no mapping at all. Nothing here invents an id — an unknown game keeps the
 * catalog id it already has.
 */
export function verifierTargetGameId(game: VerifierTargetGame | null | undefined): string | null {
  if (!game) return null;
  const byRef = game.adapterRef
    ? BUILTIN_GAMES.find((entry) => entry.internal === game.adapterRef && entry.verifierMapped)
    : undefined;
  const match = byRef ?? BUILTIN_GAMES.find((entry) => entry.label === game.name && entry.verifierMapped);
  if (!match) return null;
  return match.chainId === game.chainId ? match.registryGameId : null;
}

/** Whether `id` is the shape a verifier's `game_id` must have: 32 lowercase hex characters. */
export function isRegistryGameId(id: string): boolean {
  return /^[0-9a-f]{32}$/.test(id);
}
