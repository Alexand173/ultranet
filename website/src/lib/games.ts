import { GAMES_API_BASE_URL } from "@/lib/links";
import {
  CATEGORY_FILTERS,
  type GameCatalog,
  type GameEndpointSource,
  type GameEndpointStatus,
  type GameEconomics,
  type GameHostingModel,
  type GameRuntimePool,
  type GameRuntimeRewards,
  type GameRuntimeStatus,
  type GameSummary,
  type GameTokenModel,
} from "@/lib/games.types";

/**
 * The public catalog, read from the games service.
 *
 * Two endpoints, both of which exist in `src/games/api.rs`:
 *   GET /api/games/explore             published and active games only
 *   GET /api/games/explore/{game_id}   one of them
 *
 * The service already refuses to publish a game that could not honestly be called playable, so this
 * client's job is not to re-decide that. Its job is to refuse to *add* anything: a malformed row is
 * dropped, an unknown enum is carried as `unknown` rather than guessed, and a deployment flag that is
 * absent is read as false.
 */

export class GamesRequestError extends Error {
  constructor(
    message: string,
    public readonly status: number,
  ) {
    super(message);
    this.name = "GamesRequestError";
  }
}

const GAME_ID_PATTERN = /^[0-9a-f]{32}$/;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function readBoolean(value: unknown): boolean {
  return value === true;
}

function readInteger(value: unknown): number | null {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 0) return null;
  return value;
}

function readHosting(value: unknown): GameHostingModel {
  return value === "ultranet_hosted" || value === "owner_hosted" ? value : "unknown";
}

function readTokenModel(value: unknown): GameTokenModel {
  return value === "none" || value === "entry" || value === "reward" || value === "entry_and_reward" ? value : "unknown";
}

function readRuntimeRewards(value: unknown): GameRuntimeRewards | null {
  if (!isRecord(value)) return null;
  const units = readInteger(value.units);
  const perPlayerPerDay = readInteger(value.per_player_per_day);
  const perGamePerDay = readInteger(value.per_game_per_day);
  // Terms a page cannot read are not terms: half a policy would be rendered as a promise.
  if (units === null || perPlayerPerDay === null || perGamePerDay === null) return null;
  return {
    enabled: readBoolean(value.enabled),
    units,
    eligible: typeof value.eligible === "string" ? value.eligible : "",
    perPlayerPerDay,
    perGamePerDay,
    policyVersion: readInteger(value.policy_version),
    source: value.source === "policy" ? "policy" : "platform",
  };
}

function readRuntimePool(value: unknown): GameRuntimePool | null {
  if (!isRecord(value)) return null;
  const gameId = typeof value.game_id === "string" ? value.game_id : "";
  if (!GAME_ID_PATTERN.test(gameId)) return null;
  const funded = readInteger(value.funded);
  const reserved = readInteger(value.reserved);
  const paid = readInteger(value.paid);
  const available = readInteger(value.available);
  if (funded === null || reserved === null || paid === null || available === null) return null;
  return { gameId, funded, reserved, paid, available };
}

/**
 * The runtime behind a listing, or `null` when the service did not send one.
 *
 * An unreadable block is dropped rather than half-trusted: a page that showed "rewards enabled" from a body it
 * could not parse would be making the claim the block exists to prevent.
 */
function readRuntime(value: unknown): GameRuntimeStatus | null {
  if (!isRecord(value)) return null;
  const gameId = typeof value.game_id === "string" ? value.game_id : "";
  if (!GAME_ID_PATTERN.test(gameId)) return null;
  // The name and the noun are required, not optional niceties: they are what stopped this page describing one
  // game with another's words. A block without them is dropped, and the declared model is used instead.
  const game = typeof value.game === "string" ? value.game.trim() : "";
  const unit = typeof value.unit === "string" ? value.unit.trim() : "";
  if (!game || !unit) return null;
  const chainId = readInteger(value.chain_id);
  if (chainId === null) return null;
  const verification = value.verification === "native" ? "native" : value.verification === "adapter" ? "adapter" : null;
  if (verification === null) return null;
  const rewards = readRuntimeRewards(value.rewards);
  if (rewards === null) return null;
  const terms = typeof value.terms === "string" && value.terms.trim() ? value.terms.trim() : null;
  return {
    gameId,
    game,
    unit,
    chainId,
    verification,
    verified: readBoolean(value.verified),
    rewards,
    terms,
    pool: readRuntimePool(value.pool),
  };
}

/** What the runtime's reward state means in one line, for the card and the detail page. */
export function runtimeRewardLabel(runtime: GameRuntimeStatus): string {
  if (runtime.rewards.enabled && runtime.rewards.source === "policy") {
    return `Free to enter · ${runtime.rewards.units} base units per eligible result`;
  }
  if (runtime.rewards.source === "policy") return "Free to enter · ULTRA rewards declared, disabled on this deployment";
  // No approved policy at all: the rail is not merely declared-but-off, it is not enabled on this deployment.
  return "Free to enter · ULTRA rewards not enabled on this deployment";
}

/**
 * The terms the approved policy enforces, in the player's words, or `null` when there are none to show.
 *
 * This is the fallback for a payload that carries no `terms` sentence. The service composes that sentence now, so
 * the page normally prints it verbatim; this stays because a page must not go blank against a service build that
 * predates the field. The noun comes from the runtime (`runtime.unit`), never from a table kept here.
 */
export function runtimeRewardTerms(runtime: GameRuntimeStatus): string | null {
  const rewards = runtime.rewards;
  if (!rewards.enabled || rewards.source !== "policy") return null;
  const outcomes = rewards.eligible
    .split(",")
    .map((name) => name.trim())
    .filter(Boolean)
    .join(" or ");
  const playerLimit = `${rewards.perPlayerPerDay} per player`;
  const gameLimit = `${rewards.perGamePerDay} per game`;
  return `${rewards.units} base units for ${outcomes ? `an eligible ${outcomes} (${runtime.unit})` : runtime.unit}, up to ${playerLimit} and ${gameLimit} per UTC day.`;
}

/**
 * Why no terms are shown, in the player's words.
 *
 * Two different states must not share a sentence. A policy that exists but is switched off (a rollback leaves
 * exactly that) is not "no policy published", and telling a player nothing is published would be false. The wording
 * matches {@link runtimeRewardLabel} so a card and the page beneath it cannot contradict each other.
 */
export function runtimeRewardAbsence(runtime: GameRuntimeStatus): string {
  if (runtime.rewards.source === "policy") {
    return "ULTRA rewards are declared for this game but disabled on this deployment, so no reward is paid until an operator enables them.";
  }
  return "No approved reward policy is published for this game on this deployment, so no reward is promised.";
}

export function hostingLabel(hosting: GameHostingModel): string {
  switch (hosting) {
    case "ultranet_hosted":
      return "UltraNet-hosted";
    case "owner_hosted":
      return "Owner-hosted";
    default:
      return "Hosting unavailable";
  }
}

function readEndpointStatus(value: unknown): GameEndpointStatus {
  switch (value) {
    case "healthy":
    case "unavailable":
    case "timeout":
    case "invalid_response":
      return value;
    default:
      // Absent, unrecognised, or a value from a newer service: none of those is evidence of health.
      return "unknown";
  }
}

function readEndpointSource(value: unknown): GameEndpointSource {
  return value === "probe" || value === "announcement" ? value : "unknown";
}

/**
 * What a player is told about the owner's server, in the service's own vocabulary. "Unknown" is spelled
 * out rather than hidden, because a launch button with no note is read as a promise.
 */
export function endpointStatusLabel(status: GameEndpointStatus): string {
  switch (status) {
    case "healthy":
      return "Answering";
    case "unavailable":
      return "Not answering";
    case "timeout":
      return "No answer in time";
    case "invalid_response":
      return "Answered, but not to this protocol";
    default:
      return "Not checked yet";
  }
}

/** Whether a player may be sent there. Only a healthy or as-yet-unchecked server is offered. */
export function endpointLaunchable(status: GameEndpointStatus): boolean {
  return status === "healthy" || status === "unknown";
}

export function categoryLabel(category: string): string {
  return CATEGORY_FILTERS.find((entry) => entry.id === category)?.label ?? "Other";
}

/**
 * What the player is told about ULTRA, which depends on the deployment's own flags.
 *
 * A declared model is not an enabled one. Saying "entry payment" when the rail is switched off would be
 * the exact claim the release gates forbid, so the wording carries the state.
 */
export function tokenLabel(token: GameTokenModel, economics: GameEconomics): string {
  const rewardsOn = economics.rewardsEnabled;
  const entryOn = economics.entryPaymentsEnabled;
  switch (token) {
    case "none":
      return "Free to play";
    case "entry":
      return entryOn ? "ULTRA entry payment" : "ULTRA entry declared — payments not enabled";
    case "reward":
      return rewardsOn ? "ULTRA rewards for verified wins" : "ULTRA rewards declared — not enabled";
    case "entry_and_reward":
      if (entryOn && rewardsOn) return "ULTRA entry + rewards";
      if (entryOn) return "ULTRA entry enabled — rewards not enabled";
      if (rewardsOn) return "ULTRA entry declared — not enabled, rewards enabled";
      return "ULTRA entry + rewards declared — not enabled";
    default:
      return "ULTRA usage not reported";
  }
}

/**
 * An endpoint is only ever an https origin with a host and no credentials; anything else is not a place a
 * player can be sent. The service refuses these too, at registration and again at publication — this is the
 * second check, because a link is built from this value and a link is what a player follows.
 */
function readEndpoint(value: unknown): string | null {
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  if (trimmed.length > 300) return null;
  try {
    const url = new URL(trimmed);
    if (url.protocol !== "https:") return null;
    if (!url.hostname) return null;
    // `https://user:pass@host` would put someone's credentials in the address bar of a link we render.
    if (url.username || url.password) return null;
    return trimmed;
  } catch {
    return null;
  }
}

export function normalizeEconomics(value: unknown): GameEconomics {
  if (!isRecord(value)) return { entryPaymentsEnabled: false, rewardsEnabled: false };
  return {
    entryPaymentsEnabled: readBoolean(value.entry_payments_enabled),
    rewardsEnabled: readBoolean(value.rewards_enabled),
  };
}

/**
 * One game, or `null` when it cannot be shown truthfully.
 *
 * `null` covers a bad id, a missing name, and anything that is not an object. The catalog then simply has
 * one fewer entry, which is the honest outcome.
 */
export function normalizeGame(value: unknown, economics: GameEconomics): GameSummary | null {
  if (!isRecord(value)) return null;
  const gameId = typeof value.game_id === "string" ? value.game_id : "";
  if (!GAME_ID_PATTERN.test(gameId)) return null;
  const name = typeof value.name === "string" ? value.name.trim() : "";
  if (!name) return null;
  const description = typeof value.description === "string" ? value.description.trim() : "";
  const category = typeof value.category === "string" && value.category.trim() ? value.category.trim() : "other";
  const hosting = readHosting(value.hosting_model);
  const token = readTokenModel(value.token_model);
  const runtime = readRuntime(value.runtime);
  return {
    gameId,
    chainId: readInteger(value.chain_id),
    name,
    description,
    category,
    categoryLabel: categoryLabel(category),
    hosting,
    hostingLabel: hostingLabel(hosting),
    token,
    // A built-in game's ULTRA state is its runtime's, not its listing's declared model: the row says what the
    // catalog advertises, the runtime says what is switched on. Falling back to the declaration is correct only
    // for a game this deployment does not run.
    tokenLabel: runtime ? runtimeRewardLabel(runtime) : tokenLabel(token, economics),
    // The endpoint is only meaningful for an owner-hosted game; showing one on a game we host ourselves
    // would send players somewhere the platform does not control for no reason.
    endpoint: hosting === "owner_hosted" ? readEndpoint(value.endpoint) : null,
    resultsVerified: readBoolean(value.results_verified),
    publishedAt: readInteger(value.published_at),
    // Read whatever the hosting model: the fields are cheap, and a game that is switched between models
    // should not lose the history of what was observed.
    endpointStatus: readEndpointStatus(value.endpoint_status),
    endpointCheckedAt: readInteger(value.endpoint_checked_at),
    endpointSource: readEndpointSource(value.endpoint_source),
    runtime,
  };
}

/** Newest first. The service already orders this way; sorting here keeps the page right regardless. */
export function sortByNewest(games: GameSummary[]): GameSummary[] {
  return [...games].sort((a, b) => (b.publishedAt ?? 0) - (a.publishedAt ?? 0));
}

async function readJson(response: Response): Promise<unknown> {
  const payload = await response.json().catch(() => null);
  if (!response.ok) {
    const message = isRecord(payload) && typeof payload.message === "string" ? payload.message : `The games service returned ${response.status}`;
    throw new GamesRequestError(message, response.status);
  }
  return payload;
}

/**
 * How long one catalog read may take before it counts as no answer.
 *
 * Without this a stalled connection leaves the page on its loading state indefinitely, which reads as "the
 * site is broken" rather than "the service did not answer".
 */
export const GAMES_REQUEST_TIMEOUT_MS = 8000;

/** The caller's signal and the timeout, combined, plus a way to release the timer. */
function requestSignal(signal?: AbortSignal): { signal: AbortSignal; release: () => void } {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), GAMES_REQUEST_TIMEOUT_MS);
  const forward = () => controller.abort();
  if (signal) {
    if (signal.aborted) controller.abort();
    else signal.addEventListener("abort", forward, { once: true });
  }
  return {
    signal: controller.signal,
    release: () => {
      clearTimeout(timer);
      signal?.removeEventListener("abort", forward);
    },
  };
}

async function get(path: string, signal?: AbortSignal): Promise<unknown> {
  const guard = requestSignal(signal);
  try {
    const response = await fetch(`${GAMES_API_BASE_URL}${path}`, {
      signal: guard.signal,
      credentials: "omit",
      cache: "no-store",
      headers: { Accept: "application/json" },
    });
    return await readJson(response);
  } catch (error) {
    // Our own timer fired while the caller was still waiting: that is a read that did not answer, and it must
    // not be reported as a missing game or a missing catalog.
    if (
      error instanceof Error &&
      error.name === "AbortError" &&
      guard.signal.aborted &&
      !(signal?.aborted ?? false)
    ) {
      throw new GamesRequestError("The games service did not answer in time", 504);
    }
    throw error;
  } finally {
    guard.release();
  }
}

/** The whole public catalog in one read: the page filters and searches locally, since it is small. */
export async function fetchGameCatalog(signal?: AbortSignal): Promise<{ games: GameSummary[]; economics: GameEconomics }> {
  const payload = await get("/api/games/explore", signal);
  if (!isRecord(payload)) throw new GamesRequestError("The games service returned an unexpected body", 502);
  // A body without a `games` array is not an empty catalog, it is an answer this client cannot read.
  if (!Array.isArray(payload.games)) {
    throw new GamesRequestError("The games service returned no catalog array", 502);
  }
  const economics = normalizeEconomics(payload.economics);
  const games = payload.games
    .map((row) => normalizeGame(row, economics))
    .filter((game): game is GameSummary => game !== null);
  // Rows arrived and none of them could be read. Claiming "no games are published yet" from that would be a
  // statement about the marketplace made out of a response we could not parse.
  if (games.length === 0 && payload.games.length > 0) {
    throw new GamesRequestError("The games service returned a catalog this client cannot read", 502);
  }
  return { games: sortByNewest(games), economics };
}

export async function fetchGame(gameId: string, signal?: AbortSignal): Promise<{ game: GameSummary; economics: GameEconomics }> {
  if (!GAME_ID_PATTERN.test(gameId)) {
    throw new GamesRequestError("That is not a game id", 404);
  }
  const payload = await get(`/api/games/explore/${gameId}`, signal);
  if (!isRecord(payload)) throw new GamesRequestError("The games service returned an unexpected body", 502);
  // The detail route carries the deployment's economics too, because a game's own answer is not enough to
  // say whether its declared ULTRA usage is switched on.
  const economics = normalizeEconomics(payload.economics);
  const game = normalizeGame(payload.game, economics);
  if (!game) throw new GamesRequestError("The games service returned a game that cannot be shown", 502);
  return { game, economics };
}

/** Local filtering: a case-insensitive match on the name or the description, never on hidden fields. */
export function filterGames(games: GameSummary[], category: string, search: string): GameSummary[] {
  const needle = search.trim().toLowerCase();
  return games.filter((game) => {
    if (category !== "all" && game.category !== category) return false;
    if (!needle) return true;
    return game.name.toLowerCase().includes(needle) || game.description.toLowerCase().includes(needle);
  });
}

// --- the store's discovery model ---------------------------------------------------------------
//
// Every collection below is a filter over fields the service returns. There is no play count, rating,
// review score or price in the system, so none is invented here: "featured" is a stated presentation rule
// and each shelf is a field, not a judgement.

/** How recently published a game must be to count as "recently added". A stated window, not a top-N cut. */
export const RECENT_DAYS = 30;
const DAY_SECONDS = 86_400;

export type GameCollection = "all" | "recent" | "verified" | "owner_hosted" | "free";

export interface CollectionDefinition {
  id: GameCollection;
  label: string;
  /** What the collection selects, in the words the UI may use. */
  description: string;
}

export const COLLECTIONS: CollectionDefinition[] = [
  { id: "all", label: "All games", description: "every published game" },
  { id: "recent", label: "Recently added", description: `published in the last ${RECENT_DAYS} days` },
  { id: "verified", label: "Verified results", description: "judged by an approved deterministic module" },
  { id: "owner_hosted", label: "Owner-hosted", description: "runs on its owner's own server" },
  { id: "free", label: "Free to play", description: "declares no ULTRA entry and no ULTRA reward" },
];

export type HostingFilter = "any" | "ultranet_hosted" | "owner_hosted";

export interface GameFilters {
  category: string;
  collection: GameCollection;
  hosting: HostingFilter;
  freeToPlay: boolean;
  /** Declared entry payment: `entry` or `entry_and_reward`. */
  entry: boolean;
  /** Declared reward: `reward` or `entry_and_reward`. */
  rewards: boolean;
  verified: boolean;
  /** Published within `RECENT_DAYS`; the same window the "Recently added" collection uses. */
  recent: boolean;
  search: string;
}

export function emptyFilters(): GameFilters {
  return {
    category: "all",
    collection: "all",
    hosting: "any",
    freeToPlay: false,
    entry: false,
    rewards: false,
    verified: false,
    recent: false,
    search: "",
  };
}

/** How many filters are narrowing the result, for the button's count. Search counts as one. */
export function activeFilterCount(filters: GameFilters): number {
  return (
    (filters.category !== "all" ? 1 : 0) +
    (filters.collection !== "all" ? 1 : 0) +
    (filters.hosting !== "any" ? 1 : 0) +
    (filters.freeToPlay ? 1 : 0) +
    (filters.entry ? 1 : 0) +
    (filters.rewards ? 1 : 0) +
    (filters.verified ? 1 : 0) +
    (filters.recent ? 1 : 0) +
    (filters.search.trim() ? 1 : 0)
  );
}

function publishedWithin(game: GameSummary, now: number, days: number): boolean {
  if (game.publishedAt === null) return false;
  return now - game.publishedAt <= days * DAY_SECONDS;
}

export function inCollection(game: GameSummary, collection: GameCollection, now: number): boolean {
  switch (collection) {
    case "recent":
      return publishedWithin(game, now, RECENT_DAYS);
    case "verified":
      return game.resultsVerified;
    case "owner_hosted":
      return game.hosting === "owner_hosted";
    case "free":
      return game.token === "none";
    default:
      return true;
  }
}

/** The complete discovery filter. Every clause reads a field, and nothing is inferred from absence. */
export function applyFilters(games: GameSummary[], filters: GameFilters, now: number): GameSummary[] {
  const needle = filters.search.trim().toLowerCase();
  return games.filter((game) => {
    if (filters.category !== "all" && game.category !== filters.category) return false;
    if (!inCollection(game, filters.collection, now)) return false;
    if (filters.hosting !== "any" && game.hosting !== filters.hosting) return false;
    if (filters.freeToPlay && game.token !== "none") return false;
    if (filters.entry && !(game.token === "entry" || game.token === "entry_and_reward")) return false;
    if (filters.rewards && !(game.token === "reward" || game.token === "entry_and_reward")) return false;
    if (filters.verified && !game.resultsVerified) return false;
    if (filters.recent && !publishedWithin(game, now, RECENT_DAYS)) return false;
    if (!needle) return true;
    return game.name.toLowerCase().includes(needle) || game.description.toLowerCase().includes(needle);
  });
}

/**
 * The featured selection, and the rule it follows.
 *
 * Stated rather than measured: the newest published game of each genre, then the newest remaining games,
 * capped. It is a presentation order over `publishedAt` and `category`, not a quality or popularity claim,
 * because the catalog carries no such measurement.
 */
export const FEATURED_LIMIT = 6;
export const FEATURED_RULE =
  "One newest game per genre, then the newest remaining games. An order over publication date, not a ranking.";

export function featuredGames(games: GameSummary[], limit = FEATURED_LIMIT): GameSummary[] {
  const byNewest = sortByNewest(games);
  const chosen: GameSummary[] = [];
  const genres = new Set<string>();
  for (const game of byNewest) {
    if (chosen.length >= limit) break;
    if (genres.has(game.category)) continue;
    genres.add(game.category);
    chosen.push(game);
  }
  for (const game of byNewest) {
    if (chosen.length >= limit) break;
    if (!chosen.some((entry) => entry.gameId === game.gameId)) chosen.push(game);
  }
  return chosen;
}

/** "Published" is a date a reader can check, not a relative boast. */
export function formatPublishedDate(at: number | null): string {
  if (at === null) return "Unpublished";
  return new Date(at * 1000).toLocaleDateString("en-GB", { day: "2-digit", month: "short", year: "numeric" });
}

/**
 * A stable artwork seed from the game id alone: the same game always draws the same cover, and no two
 * games share one by accident. FNV-1a, because it is small, deterministic and needs no dependency.
 */
export function coverSeed(gameId: string): number {
  let hash = 0x811c9dc5;
  for (let index = 0; index < gameId.length; index += 1) {
    hash ^= gameId.charCodeAt(index);
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return hash >>> 0;
}

export function catalogEconomicsSummary(economics: GameEconomics): string {
  if (economics.entryPaymentsEnabled && economics.rewardsEnabled) return "Entry payments and rewards are enabled.";
  if (economics.entryPaymentsEnabled) return "Entry payments are enabled; rewards are not.";
  if (economics.rewardsEnabled) return "Rewards are enabled; entry payments are not.";
  return "No ULTRA entry payments or catalog rewards are enabled on this deployment.";
}

export type { GameCatalog };
