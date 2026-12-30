import { isUltraAddress } from "@/lib/transaction-format";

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
 * Where an owner sends the transfer that funds a game's reward pool.
 *
 * Embedded at build time, like every `NEXT_PUBLIC_*` value, so changing it means rebuilding the site — a running
 * dashboard keeps whatever was baked in. It is filtered rather than trusted: anything that is not 64 lowercase
 * hex characters becomes `null`, and the portal then names the destination in words instead of printing it. The
 * service never publishes this address on any route, so this constant and `GAMES_PAYOUT_ADDRESS` in the service's
 * own environment have to be set together; that is a deployment obligation, not something this page can check.
 *
 * A well-formed address in the wrong place is the one mistake in this flow that signing again cannot undo.
 */
const CONFIGURED_PAYOUT_ADDRESS = (process.env.NEXT_PUBLIC_GAMES_PAYOUT_ADDRESS ?? "").trim();

export const GAMES_PAYOUT_ADDRESS: string | null = isUltraAddress(CONFIGURED_PAYOUT_ADDRESS)
  ? CONFIGURED_PAYOUT_ADDRESS
  : null;

export const SEND_ULTRA_PATH = "/send-ultra" as const;
export const VALIDATOR_PROPOSAL_PATH = "/#swarm" as const;

export function getSendUltraHref(returnTo?: string): string {
  if (!returnTo) return SEND_ULTRA_PATH;
  const search = new URLSearchParams({ returnTo });
  return `${SEND_ULTRA_PATH}?${search.toString()}`;
}
