/**
 * A game's two roles, and whether this wallet may make the identity link.
 *
 * Both roles are addresses the page did not choose. The chain's owner comes from the ledger through the node's own
 * AppChain overview, and the registrant from the **owner view** of the catalog (`created_by`), which the service
 * publishes to a session and to nobody else. Neither is inferred from the other.
 *
 * What is deliberately **not** an input here: the pool. A pool reads the same whether or not the listing is linked —
 * the runtime's balance is funded by a transfer, not by a link — so a funded pool is not evidence that the link
 * exists, and this function has no way to say that it is.
 */

/** Which read the page is looking at, in the order a reader needs it. */
export type RolesRead =
  | "no_wallet"
  | "locked"
  | "auth_failed"
  | "not_signed_in"
  | "network"
  | "loaded";

export interface GameRoleInput {
  /** The address the wallet holds, or null when this browser has none at all. */
  readonly walletAddress: string | null;
  /** A key is unlocked in memory, so a signature is possible. */
  readonly unlocked: boolean;
  /** A session token is live and belongs to `walletAddress`. */
  readonly sessionLive: boolean;
  /** A sign-in was attempted and refused, in the service's own words. */
  readonly sessionError: string | null;
  readonly chainId: number | null;
  /** The chain's owner as the ledger reports it. */
  readonly chainOwner: string | null;
  /** False when the ledger recorded an alias rather than an address. */
  readonly chainOwnerIsAddress: boolean;
  /** Why the ledger read failed, when it did. */
  readonly chainProblem: string | null;
  /** The address that registered the listing, from the owner view of the catalog. */
  readonly registrant: string | null;
  /** Why the owner catalog could not be read, when it could not. */
  readonly catalogProblem: string | null;
  /** The catalog was refused for want of a session, so it was not read at all. */
  readonly needsSession: boolean;
}

export interface GameRoles {
  readonly read: RolesRead;
  /** One sentence about the state, in the service's words where it spoke. */
  readonly note: string;
  readonly chainOwner: string | null;
  readonly registrant: string | null;
  readonly wallet: string | null;
  /** True only when every condition the service will check has been met here first. */
  readonly mayLink: boolean;
  /** Why the link is not offered, when it is not. */
  readonly linkProblem: string | null;
}

/**
 * The sentence a page shows instead of a link status.
 *
 * There is no route that publishes the link, so any claim about it would be a guess. This says so once, where the
 * action is, rather than leaving a reader to conclude that a funded pool means a linked listing.
 */
export const LINK_STATE_UNREADABLE =
  "No endpoint publishes this link, so this page cannot say whether it already exists. A funded pool is not " +
  "evidence of it: the runtime's balance is a transfer, and it reads the same whether or not the listing is linked.";

export function gameRoles(input: GameRoleInput): GameRoles {
  const wallet = input.walletAddress;
  const read: RolesRead = (() => {
    if (!wallet) return "no_wallet";
    // A stored key that is locked cannot sign anything, which is the first thing a reader should fix.
    if (!input.unlocked) return "locked";
    // A refusal is the service's own word for it, and it outranks "not signed in": something was tried and said no.
    if (input.sessionError) return "auth_failed";
    if (input.needsSession || !input.sessionLive) return "not_signed_in";
    if (input.catalogProblem || input.chainProblem) return "network";
    return "loaded";
  })();

  const note = (() => {
    switch (read) {
      case "no_wallet":
        return "Connect a wallet first: both roles are addresses, and this page compares them against the one that signs.";
      case "locked":
        return "Unlock the wallet: the session and the identity link are both signed with its key.";
      case "auth_failed":
        return `The service refused the sign-in, so the registrant could not be read: ${input.sessionError ?? ""}`.trim();
      case "not_signed_in":
        return "Sign in with the wallet: the catalog that carries the registrant is the owner's view, and the service refuses it without a session. Whether this chain has a game is unknown, not empty.";
      case "network":
        return input.catalogProblem ?? input.chainProblem ?? "A read failed, so the roles below are not established.";
      default:
        return "Both roles were read: the ledger's owner of this chain, and the catalog's registrant of this listing.";
    }
  })();

  const linkProblem = (() => {
    if (read !== "loaded") return note;
    if (!input.chainOwner) return "The ledger did not name an owner for this chain, so nobody may sign for its games.";
    if (!input.chainOwnerIsAddress) {
      return "The ledger recorded an alias rather than an address for this chain's owner, so no wallet can be compared against it.";
    }
    if (wallet !== input.chainOwner) {
      return `The ledger names another address as the owner of AppChain #${input.chainId ?? "?"}, so this wallet cannot link its listing.`;
    }
    if (!input.registrant) {
      return "The catalog did not report who registered this listing. An unknown registrant cannot be checked, so nothing is signed.";
    }
    if (wallet !== input.registrant) {
      return "This wallet did not register the listing, and the service checks both roles against the same signature.";
    }
    return null;
  })();

  return {
    read,
    note,
    chainOwner: input.chainOwner,
    registrant: input.registrant,
    wallet,
    mayLink: linkProblem === null,
    linkProblem,
  };
}
