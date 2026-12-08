const DEFAULT_API_BASE_URL = "https://api.ultranetwork.cc";

export const EXPLORER_URL =
  process.env.NEXT_PUBLIC_EXPLORER_URL ?? `${DEFAULT_API_BASE_URL}/dashboard`;

export const API_BASE_URL =
  process.env.NEXT_PUBLIC_API_BASE_URL ?? DEFAULT_API_BASE_URL;

/**
 * Where the Games catalog is read from.
 *
 * The games service is a separate process from the node, but the deployment publishes it under the same
 * API origin (`/api/games/*`). It falls back to that origin, so nothing has to be configured twice; set
 * `NEXT_PUBLIC_GAMES_API_BASE_URL` only if a deployment ever publishes the catalog somewhere else.
 */
export const GAMES_API_BASE_URL =
  process.env.NEXT_PUBLIC_GAMES_API_BASE_URL ?? API_BASE_URL;

/**
 * Where the AppChain overview is read from.
 *
 * The portal cannot choose a chain without it: the ledger's overview is what says which chains exist
 * and who owns them. A deployment that proxies the call sets this to the empty string so the read
 * stays same-origin, exactly like the games base above.
 */
export const APPCHAIN_API_BASE_URL =
  process.env.NEXT_PUBLIC_APPCHAIN_API_BASE_URL ?? API_BASE_URL;

export const SEND_ULTRA_PATH = "/send-ultra" as const;
export const VALIDATOR_PROPOSAL_PATH = "/#swarm" as const;

export function getSendUltraHref(returnTo?: string): string {
  if (!returnTo) return SEND_ULTRA_PATH;
  const search = new URLSearchParams({ returnTo });
  return `${SEND_ULTRA_PATH}?${search.toString()}`;
}
