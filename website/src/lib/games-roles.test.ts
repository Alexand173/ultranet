import { describe, expect, it } from "vitest";

import { LINK_STATE_UNREADABLE, gameRoles, type GameRoleInput } from "@/lib/games-roles";

/**
 * The four states the owner's screen must tell apart, and the one thing it must never infer.
 *
 * The inputs are the two authoritative reads — the ledger's owner of the chain and the catalog's registrant of the
 * listing — plus what the page knows about its own wallet and session. The rejected input is the pool: a funded
 * pool and a linked listing are different facts, and the production record shows both halves of that (`funded
 * 500000`, link unreadable from any route).
 */

/** The address the ledger names for AppChain #3, and the one that registered the chess listing. */
const CHAIN_OWNER = "7d2cd1cc30c1088e0382b040c8b3832acf9e45feae88624d06c42cd3f9d9388e";
const OWNER = CHAIN_OWNER;
const STRANGER = "aa".repeat(32);

function input(overrides: Partial<GameRoleInput> = {}): GameRoleInput {
  return {
    walletAddress: OWNER,
    unlocked: true,
    sessionLive: true,
    sessionError: null,
    chainId: 3,
    chainOwner: CHAIN_OWNER,
    chainOwnerIsAddress: true,
    chainProblem: null,
    registrant: OWNER,
    catalogProblem: null,
    needsSession: false,
    ...overrides,
  };
}

describe("gameRoles: the read state", () => {
  it("is loaded when both roles came from their own source", () => {
    const roles = gameRoles(input());
    expect(roles.read).toBe("loaded");
    expect(roles.chainOwner).toBe(CHAIN_OWNER);
    expect(roles.registrant).toBe(OWNER);
  });

  it("says no wallet rather than showing two empty addresses", () => {
    const roles = gameRoles(input({ walletAddress: null }));
    expect(roles.read).toBe("no_wallet");
    expect(roles.mayLink).toBe(false);
    expect(roles.note).toContain("Connect a wallet");
  });

  it("says locked when a key is held but not unlocked", () => {
    expect(gameRoles(input({ unlocked: false })).read).toBe("locked");
  });

  it("says the sign-in was refused, in the service's words", () => {
    const roles = gameRoles(input({ sessionError: "the sign-in could not be verified" }));
    expect(roles.read).toBe("auth_failed");
    expect(roles.note).toContain("the sign-in could not be verified");
  });

  it("says not signed in without ever calling the catalog empty", () => {
    const roles = gameRoles(input({ needsSession: true, sessionLive: false, registrant: null }));
    expect(roles.read).toBe("not_signed_in");
    // The service refuses the owner view without a session, so the absence of a listing is not established.
    expect(roles.note).toContain("unknown, not empty");
    expect(roles.mayLink).toBe(false);
  });

  it("says a read failed, and gives the reason the service gave", () => {
    const roles = gameRoles(input({ catalogProblem: "The games service is unavailable." }));
    expect(roles.read).toBe("network");
    expect(roles.note).toBe("The games service is unavailable.");
  });

  it("treats a failed ledger read as a failed read, not as an ownerless chain", () => {
    const roles = gameRoles(input({ chainOwner: null, chainProblem: "The node could not be reached." }));
    expect(roles.read).toBe("network");
  });
});

describe("gameRoles: whether the link may be signed", () => {
  it("allows it only when this wallet is both the chain's owner and the listing's registrant", () => {
    expect(gameRoles(input()).mayLink).toBe(true);
    expect(gameRoles(input()).linkProblem).toBeNull();
  });

  it("refuses when a different address owns the chain, and names the chain", () => {
    const roles = gameRoles(input({ chainOwner: STRANGER }));
    expect(roles.mayLink).toBe(false);
    expect(roles.linkProblem).toContain("AppChain #3");
  });

  it("refuses when the wallet did not register the listing", () => {
    const roles = gameRoles(input({ registrant: STRANGER }));
    expect(roles.mayLink).toBe(false);
    expect(roles.linkProblem).toContain("did not register the listing");
  });

  it("refuses an unknown registrant instead of comparing against an empty string", () => {
    const roles = gameRoles(input({ registrant: null }));
    expect(roles.mayLink).toBe(false);
    expect(roles.linkProblem).toContain("unknown registrant cannot be checked");
  });

  it("refuses an alias owner, which no wallet can be compared against", () => {
    const roles = gameRoles(input({ chainOwner: "some-alias", chainOwnerIsAddress: false }));
    expect(roles.mayLink).toBe(false);
    expect(roles.linkProblem).toContain("alias");
  });

  it("refuses every unfinished read, because the roles have not been established", () => {
    for (const state of [
      { walletAddress: null },
      { unlocked: false },
      { sessionError: "refused" },
      { needsSession: true, sessionLive: false },
      { catalogProblem: "offline" },
    ] satisfies Partial<GameRoleInput>[]) {
      expect(gameRoles(input(state)).mayLink).toBe(false);
    }
  });
});

describe("the link's own state", () => {
  it("says it cannot be read, and that a funded pool is not evidence of it", () => {
    expect(LINK_STATE_UNREADABLE).toContain("cannot say whether it already exists");
    expect(LINK_STATE_UNREADABLE).toContain("funded pool is not");
  });
});
