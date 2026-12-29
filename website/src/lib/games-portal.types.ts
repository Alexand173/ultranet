import type {
  GameEndpointSource,
  GameEndpointStatus,
  GameHostingModel,
  GameTokenModel,
} from "@/lib/games.types";

/**
 * What the developer portal reads, and how it decides where a developer is in the flow.
 *
 * The status of a step is derived from what the service says, never from what this browser remembers doing. That
 * is the rule the whole file exists to keep: a refresh, a second tab or a different machine must reach the same
 * answer, and "I clicked publish" must never look like "it is published" if the service refused.
 */

export type ValidationScheme = "record_only" | "verified_adapter" | "unknown";
export type GameStatus = "active" | "disabled" | "unknown";
export type VerifierStatus = "submitted" | "approved" | "revoked" | "unknown";

export interface CatalogGameRecord {
  gameId: string;
  /** The identity of the chain this game belongs to. A display name is a label and is never used to match. */
  chainId: number | null;
  name: string;
  description: string;
  validationScheme: ValidationScheme;
  adapterVersion: number;
  /** The approved verifier's id, when the game is judged by one. */
  adapterRef: string | null;
  status: GameStatus;
  hostingModel: GameHostingModel;
  endpoint: string | null;
  category: string;
  tokenModel: GameTokenModel;
  publishedAt: number | null;
  createdAt: number;
  updatedAt: number;
  createdBy: string;
  endpointStatus: GameEndpointStatus;
  endpointCheckedAt: number | null;
  endpointSource: GameEndpointSource | null;
  endpointDetail: string | null;
}

/**
 * A game's reward pool, as `GET /api/games/pools/{game_id}` reports it.
 *
 * Eight columns, not five: `available` is the remainder after the two network-fee columns as well as the four an
 * owner expects, so a page that hid the fees would show books that do not add up. Every field is a count of base
 * units, never a formatted amount.
 */
export interface PoolViewRecord {
  gameId: string;
  funded: number;
  reserved: number;
  paid: number;
  withdrawn: number;
  /** Network fees held for payouts not yet confirmed. Paid by the pool, never by the platform. */
  feesReserved: number;
  /** Network fees of confirmed payouts. */
  feesPaid: number;
  /** funded − reserved − paid − withdrawn − fees_reserved − fees_paid: the only money a reward may use. */
  available: number;
}

/**
 * A game's reward policy, as `POST /api/games/pools/{game_id}/policy` returns it.
 *
 * `PolicyRow` in `src/games/pools.rs`, camelCased. This is the **only** way to see a policy: the service has no GET
 * route for one, so the reply to a proposal and the reply to a decision are the whole surface. `status` is kept as
 * the service's own word rather than a union — `proposed`, `approved` and `rejected` are what it writes today, and a
 * page that dropped an unfamiliar fourth would hide a state the operator has to act on.
 *
 * Every amount is a count of base units, never a formatted sum.
 */
export interface PolicyRowRecord {
  gameId: string;
  /** 1 for the first policy a game ever proposes; terms are never edited, so a change is a new version. */
  version: number;
  rewardUnits: number;
  /** `win`, `tie` or `win,tie` — the literal the service accepted, shown rather than reinterpreted. */
  eligibleOutcomes: string;
  perPlayerPerDay: number;
  perGamePerDay: number;
  effectiveFrom: number;
  policyHash: string;
  proposedBy: string;
  proposedAt: number;
  status: string;
  decidedBy: string | null;
  decidedAt: number | null;
  decisionNote: string | null;
}

export interface AuditEntryRecord {
  seq: number;
  gameId: string;
  at: number;
  actor: string;
  action: string;
  chainOwner: string;
  /** The service's JSON detail for the action, unparsed: it is shown as recorded rather than reinterpreted. */
  detail: string;
}

export interface VerifierVersionRecord {
  verifierId: string;
  gameId: string;
  chainId: number | null;
  version: number;
  verifierClass: string;
  status: VerifierStatus;
  moduleHash: string;
  testVectorsHash: string;
  abiVersion: number;
  inputSchema: string;
  outputSchema: string;
  submittedBy: string;
  approvedAt: number | null;
  revokedAt: number | null;
}

export interface TestVectorRecord {
  name: string;
  inputHash: string;
  expectedOutputHash: string;
  /** The bytes the expectation is about, when the service serves them (it serves vectors, never modules). */
  input: string | null;
  expectedOutput: string | null;
}

export function isPublished(game: CatalogGameRecord | null): boolean {
  return game !== null && game.publishedAt !== null;
}

/** Publication is a fact about the catalog, not a status: a disabled game can still be listed. */
export function publicationLabel(game: CatalogGameRecord): string {
  if (game.publishedAt === null) return "Registered, not published";
  return game.status === "disabled" ? "Published, disabled" : "Published";
}

/** A verifier version's own lifecycle, in the service's words. Approval is the operator's, never the owner's. */
export function verifierStatusLabel(status: VerifierStatus): string {
  switch (status) {
    case "submitted":
      return "Submitted, awaiting operator decision";
    case "approved":
      return "Approved";
    case "revoked":
      return "Revoked";
    default:
      return "Status not reported";
  }
}

/**
 * Whether passing vectors is the same as being approved.
 *
 * It never is. A vector passing is a fact about one input; approval is an operator running every published
 * vector against the module inside the registry's own transaction. The portal says both, separately, because a
 * page that merged them would be claiming an authority it does not have.
 */
export function approvalIsNotVectorSuccess(status: VerifierStatus): string {
  if (status === "approved") {
    return "Approved by an operator after every published vector was executed against the module. Approval is not something a passing vector implies on its own.";
  }
  if (status === "submitted") {
    return "The vectors below are published expectations. They have not been executed against the module here, and this verifier is not approved until an operator approves it.";
  }
  if (status === "revoked") {
    return "A revoked verifier authorises nothing, whatever its vectors say. Results are no longer judged by it.";
  }
  return "The service did not report this verifier's status, so nothing is claimed about approval.";
}

/**
 * Chain names that more than one chain carries.
 *
 * Nothing is globally unique about a name, and the ledger does not promise it is. Returning the collisions lets
 * the page say so instead of letting a reader assume the name they picked is the chain they meant.
 */
export function duplicateChainNames(chains: ReadonlyArray<{ name: string }>): string[] {
  const seen = new Map<string, number>();
  for (const chain of chains) {
    const key = chain.name.trim().toLowerCase();
    seen.set(key, (seen.get(key) ?? 0) + 1);
  }
  return [...seen.entries()].filter(([, count]) => count > 1).map(([name]) => name);
}

/**
 * What a refused funding claim means, in a sentence a developer can act on.
 *
 * Pure, so every branch is testable without a service. The case this exists for is `game_id_conflict`: a hash
 * that already funded a pool is `GamesError::Conflict`, which the service codes `game_id_conflict` because that
 * variant is shared with a real id clash. Passed through raw it sends an owner to look at their game id — the one
 * thing such a refusal is not about.
 *
 * `not_found` is the other two-in-one: the same code covers "no such game" (a listing id where the service wanted
 * the runtime row) and "the ledger has no such transaction" (a hash that has not confirmed). They are told apart
 * by what the service said, not by guessing.
 */
export function poolClaimRefusal(message: string, code: string, poolGameId: string | null): string {
  switch (code) {
    case "game_id_conflict":
      return "That transaction has already been claimed for this pool. A hash funds a pool once, so nothing was added.";
    case "not_found":
      return /transaction/i.test(message)
        ? "The ledger has no transaction with that hash yet. A transfer becomes claimable once it is confirmed."
        : `The games service knows no game by that id (${poolGameId ?? "none"}). A pool is filed under the game's runtime id, not the listing id.`;
    case "invalid_request":
      return /confirm/i.test(message)
        ? "That transaction is still pending. A claim is only accepted once the ledger shows it confirmed."
        : message;
    case "forbidden":
      return "That transaction is not a transfer from this wallet to the payout address. The ledger checks both parties, so a transfer sent from or to another address cannot fund this pool.";
    case "chain_unavailable":
      return "The ledger could not be read, so nothing was claimed and nothing was recorded.";
    case "proof_invalid":
      return "The signature was outside the window the service accepts. This device's clock is probably more than five minutes off; correct it and claim again.";
    default:
      return message;
  }
}

// --- the thirteen steps ---------------------------------------------------------------------------

export type PortalStepId =
  | "wallet"
  | "chain"
  | "game"
  | "hosting"
  | "sdk"
  | "events"
  | "token"
  | "verifier"
  | "tests"
  | "anchoring"
  | "publish"
  | "pool"
  | "monitor";

export type PortalStepKind = "action" | "reference" | "status";

export interface PortalStepDefinition {
  id: PortalStepId;
  number: number;
  title: string;
  /** One line, in the imperative, saying what the developer does here. */
  purpose: string;
  kind: PortalStepKind;
}

/**
 * The approved flow. Thirteen steps, and it is this list that decides the navigation — nothing derives a step name
 * from a count, so adding a fourteenth here would be a visible edit rather than an arithmetic accident.
 */
export const PORTAL_STEPS: readonly PortalStepDefinition[] = [
  { id: "wallet", number: 1, title: "Wallet", purpose: "Unlock the browser-held key and sign in.", kind: "action" },
  { id: "chain", number: 2, title: "AppChain", purpose: "Choose the chain you own and check it against the ledger.", kind: "action" },
  { id: "game", number: 3, title: "Game", purpose: "Register the listing, or edit it.", kind: "action" },
  { id: "hosting", number: 4, title: "Hosting", purpose: "Say where it runs and which genre it is filed under.", kind: "action" },
  { id: "sdk", number: 5, title: "SDK", purpose: "The integration contract, as served.", kind: "reference" },
  { id: "events", number: 6, title: "Events", purpose: "Resignation and agreed draw, and what the service refuses.", kind: "reference" },
  { id: "token", number: 7, title: "Token model", purpose: "Declare what the game does with ULTRA.", kind: "action" },
  { id: "verifier", number: 8, title: "Verifier", purpose: "Submit the module hash, its limits and its vectors.", kind: "action" },
  { id: "tests", number: 9, title: "Tests", purpose: "The vectors that were published, and the verifier's status.", kind: "status" },
  { id: "anchoring", number: 10, title: "Anchoring", purpose: "What anchoring is doing for this chain, and what this page can change.", kind: "status" },
  { id: "publish", number: 11, title: "Publish", purpose: "Offer the game to players, or withdraw it.", kind: "action" },
  // Money comes after publication, not before: a pool funds a game players can already reach, and the step that
  // records a transfer has nothing to record for a listing nobody can see. Monitor stays last, because it reports
  // the state everything before it produced.
  { id: "pool", number: 12, title: "Reward pool", purpose: "Record the transfer that funds this game's rewards.", kind: "action" },
  { id: "monitor", number: 13, title: "Monitor", purpose: "The game's real state, its audit trail and its public listing.", kind: "status" },
];

export function stepById(id: PortalStepId): PortalStepDefinition {
  const step = PORTAL_STEPS.find((entry) => entry.id === id);
  if (!step) throw new Error(`Unknown portal step: ${id}`);
  return step;
}

export type StepStatus = "complete" | "pending" | "blocked" | "failed" | "reference";

export interface StepState {
  status: StepStatus;
  /** Why, in a sentence a developer can act on. Always filled: a status with no reason is a guess. */
  reason: string;
}

export interface PortalFacts {
  /** A live session for the connected wallet. */
  sessionLive: boolean;
  /** A session existed and the clock says it is over, or the service refused it. */
  sessionExpired: boolean;
  walletAddress: string | null;
  chainSelected: boolean;
  /** The ledger's answer for the selected chain: true, false, or null while it has not been read. */
  ownsChain: boolean | null;
  game: CatalogGameRecord | null;
  /** The audit trail records a `configure` action for this game. */
  configured: boolean;
  verifier: VerifierVersionRecord | null;
  published: boolean;
  /**
   * Whether the pool holds anything: true, false once it was read, or null while it has not been. Null is not
   * "unfunded" — a read that failed must not turn into "you have paid nothing", which is the same mistake as
   * reading a refused catalog as "no games".
   */
  poolFunded: boolean | null;
  /**
   * The catalog could not be read. Without this the model cannot tell "this game does not exist" from "nobody
   * asked the service" — and it said the first, which is a statement about the developer's game made out of a
   * failed request.
   */
  catalogUnreadable: boolean;
}

/**
 * Where each step stands. Pure, so the same facts answer the same way on every render and in a test.
 *
 * The three reference steps (5, 6, 10) are `reference` rather than complete: they document a contract or report
 * a fact, and a tick beside them would imply the developer had to produce something there.
 */
export function stepStates(facts: PortalFacts): Record<PortalStepId, StepState> {
  const states = {} as Record<PortalStepId, StepState>;
  const unreadable = "The catalog could not be read, so this step's state is unknown. Re-read it when the service answers.";

  states.wallet = facts.sessionExpired
    ? { status: "failed", reason: "The session ended. Sign in again: the key is re-proved, not extended." }
    : facts.sessionLive
      ? { status: "complete", reason: "Signed in as the connected wallet." }
      : { status: "pending", reason: "Connect the wallet and sign the challenge." };

  states.chain = !facts.sessionLive
    ? { status: "blocked", reason: "Sign in first: the chain is compared against the connected wallet." }
    : !facts.chainSelected
      ? { status: "pending", reason: "Choose an AppChain." }
      : facts.ownsChain === null
        ? { status: "blocked", reason: "Ownership has not been read from the ledger yet." }
        : facts.ownsChain
          ? { status: "complete", reason: "The ledger names this wallet as the chain's owner." }
          : { status: "failed", reason: "The ledger names a different owner. Owner actions will be refused with 403." };

  states.game = !facts.chainSelected || facts.ownsChain === false
    ? { status: "blocked", reason: "A game is registered against a chain you own." }
    : facts.game
      ? { status: "complete", reason: "Registered, and it has an id that never changes." }
      : { status: "pending", reason: "Register the game to get its id." };

  states.hosting = !facts.game
    ? { status: "blocked", reason: "Register the game first." }
    : facts.configured
      ? { status: "complete", reason: "Hosting, genre and endpoint were accepted." }
      : { status: "pending", reason: "Choose UltraNet-hosted or owner-hosted and sign the change." };

  states.sdk = { status: "reference", reason: "Reference: the contract as the service implements it." };
  states.events = { status: "reference", reason: "Reference: the two-signature model and its refusals." };

  states.token = !facts.game
    ? { status: "blocked", reason: "Register the game first." }
    : facts.configured
      ? { status: "complete", reason: "Declared. Hosting and token model are one signed operation." }
      : { status: "pending", reason: "Declare the model; this is the same submission as step 4." };

  states.verifier = !facts.game
    ? { status: "blocked", reason: "Register the game first." }
    : facts.verifier
      ? { status: "complete", reason: `Version ${facts.verifier.version} is ${facts.verifier.status}.` }
      : { status: "pending", reason: "Submit a module hash and its test vectors." };

  states.tests = !facts.verifier
    ? { status: "blocked", reason: "A submission is what publishes vectors to look at." }
    : { status: "complete", reason: "The published vectors and the recorded status are shown below." };

  states.anchoring = { status: "reference", reason: "Read-only: this page has no anchoring control, by design." };

  states.publish = !facts.game
    ? { status: "blocked", reason: "Register the game first." }
    : !facts.configured
      ? { status: "blocked", reason: "Publication needs a hosting configuration and a genre first." }
      : facts.published
        ? { status: "complete", reason: "In the public catalog." }
        : { status: "pending", reason: "Publish when the game is ready to be played." };

  states.pool = !facts.sessionLive
    ? // The pool itself is public, but the game record it belongs to is the owner's read: without a session the
      // page knows neither the game nor its runtime id, and "register the game first" would be a statement about
      // the developer's catalog made out of a missing sign-in.
      { status: "blocked", reason: "Sign in first: this game's record, and with it the id its pool is filed under, is read with the wallet session." }
    : !facts.game
      ? { status: "blocked", reason: "Register the game first." }
      : !facts.configured
      ? { status: "blocked", reason: "Declare hosting and the ULTRA model first: a pool pays what the game declares." }
      : facts.game.tokenModel === "none"
        ? // Nothing to fund, and nothing to wait for. A `pending` here would make `nextActionableStep` offer
          // funding forever to a game that declares no ULTRA — an action whose only correct response is none.
          { status: "reference", reason: "This game declares no ULTRA, so it needs no pool." }
        : facts.poolFunded === null
          ? { status: "blocked", reason: "The pool has not been read yet, so whether it holds anything is unknown." }
          : facts.poolFunded
            ? { status: "complete", reason: "The service counts a deposit in this game's pool." }
            : { status: "pending", reason: "Send a transfer, then claim its hash here." };

  states.monitor = !facts.game
    ? { status: "blocked", reason: "Register the game first." }
    : { status: "complete", reason: "Read from the catalog, the audit trail and the public listing." };

  if (facts.catalogUnreadable) {
    for (const id of ["game", "hosting", "token", "verifier", "tests", "publish", "pool", "monitor"] as const) {
      // A step waiting on a record we never read is blocked by the read, not "pending" on the developer.
      if (states[id].status === "blocked" || states[id].status === "pending") {
        states[id] = { status: "blocked", reason: unreadable };
      }
    }
  }

  return states;
}

/** The first step that is not finished and is not blocked by an earlier one — what the page offers next. */
export function nextActionableStep(states: Record<PortalStepId, StepState>): PortalStepId | null {
  for (const step of PORTAL_STEPS) {
    if (step.kind !== "action") continue;
    const state = states[step.id];
    if (state.status === "pending" || state.status === "failed") return step.id;
    if (state.status === "blocked") return step.id;
  }
  return null;
}

export function completedActionCount(states: Record<PortalStepId, StepState>): number {
  return PORTAL_STEPS.filter((step) => step.kind === "action" && states[step.id].status === "complete").length;
}

export const ACTION_STEP_COUNT = PORTAL_STEPS.filter((step) => step.kind === "action").length;
