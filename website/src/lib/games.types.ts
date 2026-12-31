/**
 * The shapes the Games catalog page renders.
 *
 * Every field here has been observed in a response from the games service. Nothing is inferred from a
 * missing value: a game without a usable id or name is dropped rather than shown with a placeholder,
 * because a catalog that invents an entry is worse than one that is short an entry.
 */

export type GameHostingModel = "ultranet_hosted" | "owner_hosted" | "unknown";

export type GameTokenModel = "none" | "entry" | "reward" | "entry_and_reward" | "unknown";

/**
 * What the platform last observed about an owner-hosted endpoint. `unknown` is the honest default: a
 * registered URL has not been contacted yet, and a page that reads it as healthy would be asserting
 * something nobody checked.
 */
export type GameEndpointStatus = "unknown" | "healthy" | "unavailable" | "timeout" | "invalid_response";

/** Who made that observation: the platform's own probe, or the game's own signed report. */
export type GameEndpointSource = "probe" | "announcement" | "unknown";

/** The same three states every other live panel on this site uses. */
export type GameCatalogStatus = "loading" | "live" | "unavailable";

export interface GameSummary {
  gameId: string;
  chainId: number | null;
  name: string;
  description: string;
  /** One of the closed category set the games service accepts. */
  category: string;
  categoryLabel: string;
  hosting: GameHostingModel;
  hostingLabel: string;
  token: GameTokenModel;
  /** What the player is told, which depends on what the deployment actually enables. */
  tokenLabel: string;
  /** The owner's registered entry point, for an owner-hosted game. Only ever an https URL. */
  endpoint: string | null;
  /** True only when an approved deterministic module judges this game's results. */
  resultsVerified: boolean;
  /** Unix seconds when the owner offered it. Null is not possible for a published game, but is for a draft. */
  publishedAt: number | null;
  /** Whether that endpoint is answering, as of the observation below. */
  endpointStatus: GameEndpointStatus;
  /** Unix seconds of that observation; null while nothing has been observed. */
  endpointCheckedAt: number | null;
  endpointSource: GameEndpointSource;
  /**
   * The runtime this listing actually executes on, when this deployment runs the game. `null` for an ordinary
   * catalog game, whose own row is the whole truth. Present for a built-in game, and authoritative: the listing
   * states what the catalog declares, this states what is running.
   */
  runtime: GameRuntimeStatus | null;
}

/** The reward terms the runtime enforces, read from its approved policy rather than from the env caps. */
export interface GameRuntimeRewards {
  /** True only when the game's flag is on and an approved policy exists: a flag alone reserves nothing. */
  enabled: boolean;
  units: number;
  /** The eligible outcomes, as the policy names them. */
  eligible: string;
  perPlayerPerDay: number;
  perGamePerDay: number;
  policyVersion: number | null;
  /** `policy` when the terms come from an approved policy, `platform` when there is none to show. */
  source: "policy" | "platform";
}

/** The runtime's pool totals. No addresses, no hashes, no signer material. */
export interface GameRuntimePool {
  gameId: string;
  funded: number;
  reserved: number;
  paid: number;
  available: number;
}

/**
 * The execution identity behind a listing: the id the runtime, the judge, the policy and the pool are filed
 * under. It is deliberately not the listing's id, and a page must not substitute one for the other.
 */
export interface GameRuntimeStatus {
  gameId: string;
  /**
   * The service's own name for the game (`grid`, `chess`). It travels with the runtime so a page never has to
   * map a listing id to a game by hand — the table that did that is gone.
   */
  game: string;
  /** What one eligible result is called for this game, in the service's words. */
  unit: string;
  chainId: number;
  /** `native` — this service judges the game itself; `adapter` — an approved module does. */
  verification: "native" | "adapter";
  verified: boolean;
  rewards: GameRuntimeRewards;
  /**
   * The approved terms in the player's words, composed by the service. `null` when nothing is being paid —
   * `rewards.source` says whether that is a policy switched off or no policy at all.
   */
  terms: string | null;
  pool: GameRuntimePool | null;
}

/**
 * What the deployment does with ULTRA for catalog games. It travels with the data rather than being
 * assumed by the UI: a page that hard-codes "rewards" as live would lie the day the flag changes.
 */
export interface GameEconomics {
  entryPaymentsEnabled: boolean;
  rewardsEnabled: boolean;
}

export interface GameCatalog {
  status: GameCatalogStatus;
  games: GameSummary[];
  economics: GameEconomics;
  /** When this page last read the catalog, or null before the first answer. */
  updatedAt: number | null;
}

export interface CategoryFilter {
  id: string;
  label: string;
}

/**
 * The closed set, in the order the filter bar shows it. `other` is last because it is the residual, and
 * `action`-style genres are what a player scans for first.
 */
export const CATEGORY_FILTERS: CategoryFilter[] = [
  { id: "action", label: "Action" },
  { id: "puzzle", label: "Puzzle" },
  { id: "board", label: "Board" },
  { id: "strategy", label: "Strategy" },
  { id: "sports", label: "Sports" },
  { id: "racing", label: "Racing" },
  { id: "card", label: "Card" },
  { id: "casual", label: "Casual" },
  { id: "other", label: "Other" },
];

export function emptyGameCatalog(): GameCatalog {
  return {
    status: "loading",
    games: [],
    economics: { entryPaymentsEnabled: false, rewardsEnabled: false },
    updatedAt: null,
  };
}
