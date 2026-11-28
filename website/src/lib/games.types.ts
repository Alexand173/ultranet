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
