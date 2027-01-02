import { GAME_ID_PATTERN } from "@/lib/games-admin";
import { gamesGet, gamesPost, GamesApiError, isRecord } from "@/lib/games-transport";
import type {
  AuditEntryRecord,
  CatalogGameRecord,
  GameStatus,
  PolicyRowRecord,
  PoolViewRecord,
  TestVectorRecord,
  ValidationScheme,
  VerifierStatus,
  VerifierVersionRecord,
} from "@/lib/games-portal.types";
import type {
  GameEndpointSource,
  GameEndpointStatus,
  GameHostingModel,
  GameTokenModel,
} from "@/lib/games.types";

/**
 * The developer portal's reads and writes, against the routes the service already has.
 *
 * Reads normalise; they never fill a gap. An unrecognised enum becomes `unknown`, an absent number becomes
 * `null`, and a row without a usable id is dropped rather than displayed with a placeholder — the same rule the
 * public catalog client follows, for the same reason: a management screen that invents a value is a screen an
 * owner will make a decision from.
 *
 * Writes take a body that `games-admin-signing.ts` built. Nothing here signs, and nothing here can: a body
 * without a proof is refused by the service, which is the point.
 */

function readInteger(value: unknown): number | null {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0 ? value : null;
}

function readText(value: unknown): string {
  return typeof value === "string" ? value.trim() : "";
}

function readNullableText(value: unknown): string | null {
  return typeof value === "string" && value.trim() ? value.trim() : null;
}

function readHosting(value: unknown): GameHostingModel {
  return value === "ultranet_hosted" || value === "owner_hosted" ? value : "unknown";
}

function readTokenModel(value: unknown): GameTokenModel {
  return value === "none" || value === "entry" || value === "reward" || value === "entry_and_reward" ? value : "unknown";
}

function readScheme(value: unknown): ValidationScheme {
  return value === "record_only" || value === "verified_adapter" ? value : "unknown";
}

function readStatus(value: unknown): GameStatus {
  return value === "active" || value === "disabled" ? value : "unknown";
}

function readEndpointStatus(value: unknown): GameEndpointStatus {
  switch (value) {
    case "healthy":
    case "unavailable":
    case "timeout":
    case "invalid_response":
      return value;
    default:
      // Absent or unrecognised is never evidence of health.
      return "unknown";
  }
}

function readEndpointSource(value: unknown): GameEndpointSource | null {
  return value === "probe" || value === "announcement" ? value : null;
}

function readVerifierStatus(value: unknown): VerifierStatus {
  return value === "submitted" || value === "approved" || value === "revoked" ? value : "unknown";
}

/** One catalog game, or `null` when the row cannot be named — a record without an id is not a record. */
export function normalizeCatalogGame(value: unknown): CatalogGameRecord | null {
  if (!isRecord(value)) return null;
  const gameId = readText(value.game_id);
  if (!GAME_ID_PATTERN.test(gameId)) return null;
  const publishedAt = readInteger(value.published_at);
  return {
    gameId,
    chainId: readInteger(value.chain_id),
    name: readText(value.name),
    description: typeof value.description === "string" ? value.description : "",
    validationScheme: readScheme(value.validation_scheme),
    adapterVersion: readInteger(value.adapter_version) ?? 0,
    adapterRef: readNullableText(value.adapter_ref),
    status: readStatus(value.status),
    hostingModel: readHosting(value.hosting_model),
    endpoint: readNullableText(value.endpoint),
    category: readText(value.category) || "other",
    tokenModel: readTokenModel(value.token_model),
    // `published_at` is the publication fact. Null is not "unknown": a registered game that was never published
    // has no publication, and the difference is what step 11 is about.
    publishedAt,
    createdAt: readInteger(value.created_at) ?? 0,
    updatedAt: readInteger(value.updated_at) ?? 0,
    createdBy: readText(value.created_by),
    endpointStatus: readEndpointStatus(value.endpoint_status),
    endpointCheckedAt: readInteger(value.endpoint_checked_at),
    endpointSource: readEndpointSource(value.endpoint_source),
    endpointDetail: readNullableText(value.endpoint_detail),
  };
}

export function normalizeAuditEntry(value: unknown): AuditEntryRecord | null {
  if (!isRecord(value)) return null;
  const seq = readInteger(value.seq);
  if (seq === null) return null;
  return {
    seq,
    gameId: readText(value.game_id),
    at: readInteger(value.at) ?? 0,
    actor: readText(value.actor),
    action: readText(value.action),
    chainOwner: readText(value.chain_owner),
    detail: typeof value.detail === "string" ? value.detail : "",
  };
}

export function normalizeVerifierVersion(value: unknown): VerifierVersionRecord | null {
  if (!isRecord(value)) return null;
  const verifierId = readText(value.verifier_id);
  if (!verifierId) return null;
  return {
    verifierId,
    gameId: readText(value.game_id),
    chainId: readInteger(value.chain_id),
    version: readInteger(value.version) ?? 0,
    // Two shapes, one field: a submission's reply is the `Verifier` struct (`class`), while the public
    // listing is `verifier_view` (`verifier_class`). Reading only one of them made a just-submitted verifier
    // display its class as "unknown" until the page was reloaded.
    verifierClass: readText(value.verifier_class) || readText(value.class) || "unknown",
    status: readVerifierStatus(value.status),
    moduleHash: readText(value.module_hash),
    testVectorsHash: readText(value.test_vectors_hash),
    abiVersion: readInteger(value.abi_version) ?? 0,
    inputSchema: readText(value.input_schema),
    outputSchema: readText(value.output_schema),
    submittedBy: readText(value.submitted_by),
    approvedAt: readInteger(value.approved_at),
    revokedAt: readInteger(value.revoked_at),
  };
}

export function normalizeTestVector(value: unknown): TestVectorRecord | null {
  if (!isRecord(value)) return null;
  const name = readText(value.name);
  if (!name) return null;
  return {
    name,
    inputHash: readText(value.input_hash),
    expectedOutputHash: readText(value.expected_output_hash),
    input: readNullableText(value.input),
    expectedOutput: readNullableText(value.expected_output),
  };
}

/**
 * A reward pool, or `null` when it cannot be shown.
 *
 * All eight columns or nothing. `available` is what an owner funds against, and the service computes it as
 * `funded - reserved - paid - withdrawn - fees_reserved - fees_paid`; a column this reader defaulted to zero would
 * print a balance the ledger never agreed to. `pool` answers an empty pool with a row of zeros, so a zero here is
 * always a number the service sent.
 */
export function normalizePool(value: unknown): PoolViewRecord | null {
  if (!isRecord(value)) return null;
  const gameId = readText(value.game_id);
  if (!GAME_ID_PATTERN.test(gameId)) return null;
  const funded = readInteger(value.funded);
  const reserved = readInteger(value.reserved);
  const paid = readInteger(value.paid);
  const withdrawn = readInteger(value.withdrawn);
  const feesReserved = readInteger(value.fees_reserved);
  const feesPaid = readInteger(value.fees_paid);
  const available = readInteger(value.available);
  const columns = [funded, reserved, paid, withdrawn, feesReserved, feesPaid, available];
  if (columns.some((amount) => amount === null)) return null;
  return {
    gameId,
    funded: funded as number,
    reserved: reserved as number,
    paid: paid as number,
    withdrawn: withdrawn as number,
    feesReserved: feesReserved as number,
    feesPaid: feesPaid as number,
    available: available as number,
  };
}

/**
 * A reward policy row, or `null` when it cannot be shown.
 *
 * Stricter than the pool reader in one place: `version` and `status` are required, because they are the only
 * evidence a proposal exists and where it stands. A row with terms but no version is a row the operator would read
 * as "proposed" while nothing was stored under a number the decision route can name.
 */
export function normalizePolicyRow(value: unknown): PolicyRowRecord | null {
  if (!isRecord(value)) return null;
  const gameId = readText(value.game_id);
  const policyHash = readText(value.policy_hash);
  const status = readText(value.status);
  const version = readInteger(value.version);
  const rewardUnits = readInteger(value.reward_units);
  const perPlayerPerDay = readInteger(value.per_player_per_day);
  const perGamePerDay = readInteger(value.per_game_per_day);
  const effectiveFrom = readInteger(value.effective_from);
  const proposedAt = readInteger(value.proposed_at);
  if (!GAME_ID_PATTERN.test(gameId) || policyHash.length === 0 || status.length === 0) return null;
  if (version === null || version < 1) return null;
  const terms = [rewardUnits, perPlayerPerDay, perGamePerDay, effectiveFrom, proposedAt];
  if (terms.some((term) => term === null)) return null;
  return {
    gameId,
    version,
    rewardUnits: rewardUnits as number,
    eligibleOutcomes: readText(value.eligible_outcomes),
    perPlayerPerDay: perPlayerPerDay as number,
    perGamePerDay: perGamePerDay as number,
    effectiveFrom: effectiveFrom as number,
    policyHash,
    proposedBy: readText(value.proposed_by),
    proposedAt: proposedAt as number,
    status,
    decidedBy: readNullableText(value.decided_by),
    decidedAt: readInteger(value.decided_at),
    decisionNote: readNullableText(value.decision_note),
  };
}

function rows<T>(payload: unknown, key: string, normalize: (value: unknown) => T | null, what: string): T[] {
  if (!isRecord(payload) || !Array.isArray(payload[key])) {
    throw new GamesApiError(`The games service returned no ${what} array.`, 502, "unreadable_response");
  }
  return payload[key].map(normalize).filter((row): row is T => row !== null);
}

// --- reads ----------------------------------------------------------------------------------------

/**
 * What an owner read needs: the wallet session that proves who is asking, and a way to abort.
 *
 * `sessionToken` is required rather than optional because these routes answer `401` without one. Making it
 * optional would let a caller omit it and read the refusal as "you own nothing" — the exact conflation this
 * type exists to prevent.
 */
export interface OwnerReadOptions {
  sessionToken: string;
  signal?: AbortSignal;
}

/**
 * Every game on one AppChain, including the unpublished ones only its owner can see.
 *
 * "Its owner" is the chain's *current* L1 owner, decided by the service against the ledger on every request:
 * a wallet that does not hold the chain gets an empty list, and one that no longer holds it loses the games
 * with the chain.
 */
export async function fetchChainGames(chainId: number, options: OwnerReadOptions): Promise<CatalogGameRecord[]> {
  const payload = await gamesGet(`/api/games/catalog?chain_id=${encodeURIComponent(String(chainId))}`, options);
  return rows(payload, "games", normalizeCatalogGame, "catalog");
}

/** One game by id, published or not. A 404 here means no such game, or one on a chain this wallet does not hold. */
export async function fetchCatalogGame(gameId: string, options: OwnerReadOptions): Promise<CatalogGameRecord> {
  if (!GAME_ID_PATTERN.test(gameId)) {
    throw new GamesApiError("That is not a game id.", 404, "not_found");
  }
  const payload = await gamesGet(`/api/games/catalog/${gameId}`, options);
  if (!isRecord(payload)) throw new GamesApiError("The games service returned an unexpected body.", 502, "unreadable_response");
  const game = normalizeCatalogGame(payload);
  if (!game) throw new GamesApiError("The games service returned a game that cannot be shown.", 502, "unreadable_response");
  return game;
}

/**
 * The audit trail: every accepted owner action, with the address that signed and the chain owner at the time.
 *
 * This is also how the portal knows a game was configured. `hosting_model` and `category` have defaults, so the
 * record alone cannot distinguish "chose the default" from "never chose"; the audit row can.
 */
export async function fetchGameHistory(gameId: string, options: OwnerReadOptions): Promise<AuditEntryRecord[]> {
  const payload = await gamesGet(`/api/games/catalog/${gameId}/history`, options);
  return rows(payload, "history", normalizeAuditEntry, "history");
}

export async function fetchVerifierVersions(gameId: string, signal?: AbortSignal): Promise<VerifierVersionRecord[]> {
  const payload = await gamesGet(`/api/games/verifiers/${encodeURIComponent(gameId)}`, { signal });
  return rows(payload, "verifiers", normalizeVerifierVersion, "verifier");
}

export async function fetchVerifierVersion(verifierId: string, signal?: AbortSignal): Promise<VerifierVersionRecord> {
  const payload = await gamesGet(`/api/games/verifiers/${encodeURIComponent(verifierId)}/public`, { signal });
  if (!isRecord(payload)) throw new GamesApiError("The games service returned an unexpected body.", 502, "unreadable_response");
  const verifier = normalizeVerifierVersion(payload.verifier);
  if (!verifier) throw new GamesApiError("The games service returned a verifier that cannot be shown.", 502, "unreadable_response");
  return verifier;
}

/**
 * The published vectors. An empty list is a real answer — "that verifier published none" comes back as a 404 with
 * that message — so it is returned as empty rather than thrown, and the page can say why.
 */
export async function fetchVerifierVectors(verifierId: string, signal?: AbortSignal): Promise<TestVectorRecord[]> {
  try {
    const payload = await gamesGet(`/api/games/verifiers/${encodeURIComponent(verifierId)}/test-vectors`, { signal });
    return rows(payload, "vectors", normalizeTestVector, "vectors");
  } catch (error) {
    if (error instanceof GamesApiError && error.status === 404) return [];
    throw error;
  }
}

/** The highest-numbered submission for a game: the one an approval would apply to next. */
export function latestVerifier(versions: VerifierVersionRecord[]): VerifierVersionRecord | null {
  if (versions.length === 0) return null;
  return versions.reduce((highest, entry) => (entry.version > highest.version ? entry : highest));
}

/** Whether the audit trail records a deployment configuration for this game. */
export function hasConfiguration(history: AuditEntryRecord[]): boolean {
  return history.some((entry) => entry.action === "configure");
}

/**
 * One game's reward pool.
 *
 * No session: `pool_status` is public, because the books a player's reward rests on are not a secret. The id is a
 * *catalog* row — the service resolves the path through `catalog_game` before it reads a pool — so a built-in game
 * must be asked about by its runtime id, not by the listing id it is published under.
 */
export async function fetchPool(gameId: string, signal?: AbortSignal): Promise<PoolViewRecord> {
  const payload = await gamesGet(`/api/games/pools/${encodeURIComponent(gameId)}`, { signal });
  const pool = normalizePool(payload);
  if (!pool) throw new GamesApiError("The games service returned a pool that cannot be shown.", 502, "unreadable_response");
  return pool;
}

// --- writes ---------------------------------------------------------------------------------------

/**
 * Writes return the record the service now holds, not an acknowledgement. A caller that renders this response is
 * rendering what the database was told to keep; a caller that rendered its own request instead would show a
 * change the service may have refused.
 */
export async function registerGame(body: unknown, signal?: AbortSignal): Promise<CatalogGameRecord> {
  const payload = await gamesPost("/api/games/catalog", body, { signal });
  const game = normalizeCatalogGame(payload);
  if (!game) throw new GamesApiError("The registration was accepted but the reply cannot be read.", 502, "unreadable_response");
  return game;
}

export async function updateGame(gameId: string, body: unknown, signal?: AbortSignal): Promise<CatalogGameRecord> {
  const payload = await gamesPost(`/api/games/catalog/${gameId}/update`, body, { signal });
  const game = normalizeCatalogGame(payload);
  if (!game) throw new GamesApiError("The update was accepted but the reply cannot be read.", 502, "unreadable_response");
  return game;
}

export async function configureDeployment(gameId: string, body: unknown, signal?: AbortSignal): Promise<CatalogGameRecord> {
  const payload = await gamesPost(`/api/games/catalog/${gameId}/deployment`, body, { signal });
  const game = normalizeCatalogGame(payload);
  if (!game) throw new GamesApiError("The configuration was accepted but the reply cannot be read.", 502, "unreadable_response");
  return game;
}

export async function setPublished(gameId: string, body: unknown, signal?: AbortSignal): Promise<CatalogGameRecord> {
  const payload = await gamesPost(`/api/games/catalog/${gameId}/publish`, body, { signal });
  const game = normalizeCatalogGame(payload);
  if (!game) throw new GamesApiError("The publication change was accepted but the reply cannot be read.", 502, "unreadable_response");
  return game;
}

/**
 * Claim one confirmed L1 transfer as a deposit into a game's pool.
 *
 * The reply is the pool as it stands *after* the deposit, so a caller renders the service's numbers rather than
 * adding the amount it sent to the number it last read. Owner-proof authorisation only — no session token — and
 * the service still checks the ledger: the hash must be a confirmed transfer from the signing wallet to the
 * payout address, and it funds one pool once.
 */
export async function claimPoolFunding(gameId: string, body: unknown, signal?: AbortSignal): Promise<PoolViewRecord> {
  const payload = await gamesPost(`/api/games/pools/${encodeURIComponent(gameId)}/funding`, body, { signal });
  const pool = normalizePool(payload);
  if (!pool) throw new GamesApiError("The claim was accepted but the reply cannot be read.", 502, "unreadable_response");
  return pool;
}

/**
 * Propose a reward policy for a game. Owner-signed, and inert.
 *
 * The reply is the stored row at `status: "proposed"`, so rendering it shows the version number the operator will
 * decide on rather than an acknowledgement. Nothing in this call can make the policy pay: approval is a separate
 * route that takes the deployment's operator token and has no CORS preflight, so it cannot be reached from here.
 *
 * The id in the path must be the game's **runtime** identity — the same rule as the pool itself, since the service
 * re-digests the id it is given and keys the policy by it.
 */
export async function proposePoolPolicy(gameId: string, body: unknown, signal?: AbortSignal): Promise<PolicyRowRecord> {
  const payload = await gamesPost(`/api/games/pools/${encodeURIComponent(gameId)}/policy`, body, { signal });
  const policy = normalizePolicyRow(payload);
  if (!policy) throw new GamesApiError("The proposal was accepted but the reply cannot be read.", 502, "unreadable_response");
  return policy;
}

export async function submitVerifier(body: unknown, signal?: AbortSignal): Promise<VerifierVersionRecord> {
  const payload = await gamesPost("/api/games/verifiers", body, { signal });
  const verifier = normalizeVerifierVersion(payload);
  if (!verifier) throw new GamesApiError("The submission was accepted but the reply cannot be read.", 502, "unreadable_response");
  return verifier;
}
/**
 * Make the one identity link this service makes: Ultra Chess's listing to its built-in runtime.
 *
 * The service answers `created`: `true` for a link it just wrote, and `false` for the identical pair it already
 * holds — "say so and write nothing, rather than failing a replayed request". Both answers mean the listing now
 * answers as its runtime, so this returns that fact instead of the envelope, and a caller cannot read the
 * idempotent answer as a refusal. (The Android administration screen made exactly that mistake once.)
 */
export async function linkChessIdentity(body: unknown, signal?: AbortSignal): Promise<boolean> {
  const payload = await gamesPost("/api/games/identities", body, { signal });
  return isRecord(payload) && payload.created === true;
}
/**
 * The portal's query string after `updates`, keeping every key it did not touch.
 *
 * Extracted because the shell got this wrong once in a way only a browser showed: two updates in one tick each
 * rebuilt the string from the render's snapshot, so selecting a chain and then adopting a game left the chain
 * out of the URL — and a reload then came back with a game but no chain.
 */
export function mergePortalQuery(current: string, updates: Record<string, string | null>): string {
  const next = new URLSearchParams(current.replace(/^\?/, ""));
  for (const [key, value] of Object.entries(updates)) {
    if (value === null) next.delete(key);
    else next.set(key, value);
  }
  return next.toString();
}
