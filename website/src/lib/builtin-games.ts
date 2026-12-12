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
}

export const BUILTIN_GAMES: readonly BuiltinGame[] = [
  { internal: "grid", label: "UltraGrid", registryGameId: "7a358592d71c98b2d4682f4fda79ebbe", chainId: 1 },
];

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
    ? BUILTIN_GAMES.find((entry) => entry.internal === game.adapterRef)
    : undefined;
  const match = byRef ?? BUILTIN_GAMES.find((entry) => entry.label === game.name);
  if (!match) return null;
  return match.chainId === game.chainId ? match.registryGameId : null;
}

/** Whether `id` is the shape a verifier's `game_id` must have: 32 lowercase hex characters. */
export function isRegistryGameId(id: string): boolean {
  return /^[0-9a-f]{32}$/.test(id);
}
