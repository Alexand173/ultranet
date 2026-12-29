import { describe, expect, it } from "vitest";
import {
  mergePortalQuery,
  hasConfiguration,
  latestVerifier,
  normalizeAuditEntry,
  normalizeCatalogGame,
  normalizePolicyRow,
  normalizePool,
  normalizeTestVector,
  normalizeVerifierVersion,
} from "@/lib/games-portal";
import {
  ACTION_STEP_COUNT,
  PORTAL_STEPS,
  approvalIsNotVectorSuccess,
  completedActionCount,
  duplicateChainNames,
  nextActionableStep,
  poolClaimRefusal,
  publicationLabel,
  stepStates,
  verifierStatusLabel,
  type CatalogGameRecord,
  type PortalFacts,
} from "@/lib/games-portal.types";

/**
 * What the portal believes, and why.
 *
 * The step model is a pure function of facts the service returned, so it is testable without a DOM: a refused
 * change cannot look complete because completion is never stored, only derived.
 */

const GAME_ID = "0123456789abcdef0123456789abcdef";

function game(overrides: Partial<CatalogGameRecord> = {}): CatalogGameRecord {
  return {
    gameId: GAME_ID,
    chainId: 7,
    name: "Neon Drift",
    description: "Racing",
    validationScheme: "record_only",
    adapterVersion: 0,
    adapterRef: null,
    status: "active",
    hostingModel: "ultranet_hosted",
    endpoint: null,
    category: "racing",
    tokenModel: "none",
    publishedAt: null,
    createdAt: 1_764_000_000,
    updatedAt: 1_764_000_000,
    createdBy: "a".repeat(64),
    endpointStatus: "unknown",
    endpointCheckedAt: null,
    endpointSource: null,
    endpointDetail: null,
    ...overrides,
  };
}

function facts(overrides: Partial<PortalFacts> = {}): PortalFacts {
  return {
    sessionLive: true,
    sessionExpired: false,
    walletAddress: "a".repeat(64),
    chainSelected: true,
    ownsChain: true,
    game: null,
    configured: false,
    verifier: null,
    published: false,
    poolFunded: null,
    catalogUnreadable: false,
    ...overrides,
  };
}

describe("the approved scope", () => {
  it("is thirteen steps, in the order the plan names them", () => {
    expect(PORTAL_STEPS).toHaveLength(13);
    expect(PORTAL_STEPS.map((step) => step.id)).toEqual([
      "wallet",
      "chain",
      "game",
      "hosting",
      "sdk",
      "events",
      "token",
      "verifier",
      "tests",
      "anchoring",
      "publish",
      "pool",
      "monitor",
    ]);
    expect(PORTAL_STEPS.map((step) => step.number)).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13]);
  });

  it("separates the eight steps that change something from the five that only report", () => {
    // Changing: wallet session, chain choice, registration, hosting, token model, verifier, publication, funding.
    // Reporting: the SDK and events contracts, the vector results, anchoring and monitoring.
    expect(ACTION_STEP_COUNT).toBe(8);
    expect(PORTAL_STEPS.filter((step) => step.kind === "action")).toHaveLength(8);
    expect(PORTAL_STEPS.filter((step) => step.kind === "reference")).toHaveLength(2);
    expect(PORTAL_STEPS.filter((step) => step.kind === "status")).toHaveLength(3);
  });

  it("puts the pool immediately after publication, before the step that only reports", () => {
    const order = PORTAL_STEPS.map((step) => step.id);
    expect(order.indexOf("pool")).toBe(order.indexOf("publish") + 1);
    expect(order.at(-1)).toBe("monitor");
  });
});

describe("reading a catalog record", () => {
  it("keeps every field the service reported", () => {
    const record = normalizeCatalogGame({
      game_id: GAME_ID,
      chain_id: 7,
      name: "Neon Drift",
      description: "Racing",
      validation_scheme: "verified_adapter",
      adapter_version: 2,
      adapter_ref: "f".repeat(32),
      status: "active",
      hosting_model: "owner_hosted",
      endpoint: "https://play.example.com",
      category: "racing",
      token_model: "reward",
      published_at: 1_764_000_500,
      created_at: 1_764_000_000,
      updated_at: 1_764_000_500,
      created_by: "a".repeat(64),
      endpoint_status: "healthy",
      endpoint_checked_at: 1_764_000_400,
      endpoint_source: "probe",
      endpoint_detail: "ok",
    });
    expect(record?.chainId).toBe(7);
    expect(record?.hostingModel).toBe("owner_hosted");
    expect(record?.endpoint).toBe("https://play.example.com");
    expect(record?.adapterRef).toBe("f".repeat(32));
    expect(record?.publishedAt).toBe(1_764_000_500);
    expect(record?.endpointStatus).toBe("healthy");
  });

  it("drops a row with no usable id rather than showing a placeholder", () => {
    expect(normalizeCatalogGame({ game_id: "short", name: "x" })).toBeNull();
    expect(normalizeCatalogGame({ name: "x" })).toBeNull();
    expect(normalizeCatalogGame(null)).toBeNull();
  });

  it("carries an unrecognised enum as unknown instead of guessing", () => {
    const record = normalizeCatalogGame({
      game_id: GAME_ID,
      name: "x",
      hosting_model: "cloud_hosted",
      token_model: "money",
      validation_scheme: "magic",
      status: "paused",
      endpoint_status: "great",
    });
    expect(record?.hostingModel).toBe("unknown");
    expect(record?.tokenModel).toBe("unknown");
    expect(record?.validationScheme).toBe("unknown");
    expect(record?.status).toBe("unknown");
    // And an absent observation is never healthy.
    expect(record?.endpointStatus).toBe("unknown");
  });

  it("reads `published_at: null` as unpublished, which is a fact rather than a gap", () => {
    const record = normalizeCatalogGame({ game_id: GAME_ID, name: "x", published_at: null });
    expect(record?.publishedAt).toBeNull();
    expect(publicationLabel(record!)).toBe("Registered, not published");
  });
});

describe("publication labels distinguish the three states", () => {
  it("says published, published-and-disabled, and registered", () => {
    expect(publicationLabel(game({ publishedAt: 1 }))).toBe("Published");
    expect(publicationLabel(game({ publishedAt: 1, status: "disabled" }))).toBe("Published, disabled");
    expect(publicationLabel(game({ publishedAt: null }))).toBe("Registered, not published");
  });
});

describe("audit trail", () => {
  it("reads entries and keeps the detail as recorded", () => {
    const entry = normalizeAuditEntry({
      seq: 3,
      game_id: GAME_ID,
      at: 1_764_000_000,
      actor: "a".repeat(64),
      action: "configure",
      chain_owner: "a".repeat(64),
      detail: '{"hosting_model":"owner_hosted"}',
    });
    expect(entry?.action).toBe("configure");
    expect(entry?.detail).toContain("owner_hosted");
    expect(normalizeAuditEntry({ at: 1 })).toBeNull();
  });

  it("is how a game is known to have been configured, because the record cannot say", () => {
    expect(hasConfiguration([{ seq: 1, gameId: GAME_ID, at: 0, actor: "", action: "register", chainOwner: "", detail: "" }])).toBe(false);
    expect(
      hasConfiguration([
        { seq: 1, gameId: GAME_ID, at: 0, actor: "", action: "register", chainOwner: "", detail: "" },
        { seq: 2, gameId: GAME_ID, at: 0, actor: "", action: "configure", chainOwner: "", detail: "" },
      ]),
    ).toBe(true);
  });
});

describe("verifier versions", () => {
  const version = (number: number, status: "submitted" | "approved" | "revoked" = "submitted") => ({
    verifierId: `${number}`.repeat(32).slice(0, 32),
    gameId: GAME_ID,
    chainId: 7,
    version: number,
    verifierClass: "replay",
    status,
    moduleHash: "aa".repeat(32),
    testVectorsHash: "bb".repeat(32),
    abiVersion: 1,
    inputSchema: "result/v1",
    outputSchema: "outcome/v1",
    submittedBy: "a".repeat(64),
    approvedAt: null,
    revokedAt: null,
  });

  it("picks the highest version, which is the one an approval would apply to", () => {
    expect(latestVerifier([])).toBeNull();
    expect(latestVerifier([version(1), version(3), version(2)])?.version).toBe(3);
  });

  it("names the lifecycle in the service's words", () => {
    expect(verifierStatusLabel("submitted")).toContain("awaiting operator");
    expect(verifierStatusLabel("approved")).toBe("Approved");
    expect(verifierStatusLabel("revoked")).toBe("Revoked");
    expect(verifierStatusLabel("unknown")).toContain("not reported");
  });

  it("never says a passing vector is an approval", () => {
    expect(approvalIsNotVectorSuccess("submitted")).toContain("not approved");
    expect(approvalIsNotVectorSuccess("approved")).toContain("not something a passing vector implies");
    expect(approvalIsNotVectorSuccess("revoked")).toContain("authorises nothing");
    expect(approvalIsNotVectorSuccess("unknown")).toContain("nothing is claimed");
  });

  it("reads the class from either shape the service uses", () => {
    // A submission's reply is the `Verifier` struct, whose field is `class`; the public listing is
    // `verifier_view`, whose field is `verifier_class`. Reading one made a just-submitted verifier display its
    // class as "unknown" until the page was reloaded — found in the browser, pinned here.
    expect(normalizeVerifierVersion({ verifier_id: "v", class: "replay" })?.verifierClass).toBe("replay");
    expect(normalizeVerifierVersion({ verifier_id: "v", verifier_class: "event_state" })?.verifierClass).toBe("event_state");
    expect(normalizeVerifierVersion({ verifier_id: "v" })?.verifierClass).toBe("unknown");
  });

  it("drops a version row with no id", () => {
    expect(normalizeVerifierVersion({ version: 1 })).toBeNull();
    expect(normalizeVerifierVersion({ verifier_id: "v", status: "strange" })?.status).toBe("unknown");
  });

  it("reads a vector without inventing the bytes it does not serve", () => {
    expect(normalizeTestVector({ name: "alpha", input_hash: "aa", expected_output_hash: "bb" })).toEqual({
      name: "alpha",
      inputHash: "aa",
      expectedOutputHash: "bb",
      input: null,
      expectedOutput: null,
    });
  });
});

describe("chain names are labels", () => {
  it("reports a name two chains share, so a reader is warned", () => {
    expect(duplicateChainNames([{ name: "Mainnet" }, { name: "mainnet " }, { name: "Test" }])).toEqual(["mainnet"]);
    expect(duplicateChainNames([{ name: "A" }, { name: "B" }])).toEqual([]);
  });
});

describe("step status is derived, never remembered", () => {
  it("starts at the wallet", () => {
    const states = stepStates(facts({ sessionLive: false, chainSelected: false, ownsChain: null }));
    expect(states.wallet.status).toBe("pending");
    expect(states.chain.status).toBe("blocked");
    expect(nextActionableStep(states)).toBe("wallet");
  });

  it("refuses to let a chain be claimed when the ledger names another owner", () => {
    const states = stepStates(facts({ ownsChain: false }));
    expect(states.chain.status).toBe("failed");
    expect(states.chain.reason).toContain("403");
    expect(states.game.status).toBe("blocked");
  });

  it("blocks the game step until a chain is chosen and owned", () => {
    expect(stepStates(facts({ chainSelected: false })).game.status).toBe("blocked");
    expect(stepStates(facts({ ownsChain: null })).chain.status).toBe("blocked");
    expect(stepStates(facts()).game.status).toBe("pending");
    expect(stepStates(facts({ game: game() })).game.status).toBe("complete");
  });

  it("lets a refresh settle everything: the same facts always give the same answer", () => {
    const input = facts({ game: game(), configured: true, published: true });
    expect(stepStates(input)).toEqual(stepStates({ ...input }));
    expect(stepStates(input).publish.status).toBe("complete");
  });

  it("treats hosting and token model as one signed operation, and says so", () => {
    const unconfigured = stepStates(facts({ game: game() }));
    expect(unconfigured.hosting.status).toBe("pending");
    expect(unconfigured.token.status).toBe("pending");
    expect(unconfigured.publish.status).toBe("blocked");

    const configured = stepStates(facts({ game: game(), configured: true }));
    expect(configured.hosting.status).toBe("complete");
    expect(configured.token.status).toBe("complete");
    expect(configured.token.reason).toContain("one signed operation");
  });

  it("requires a verifier submission before there are vectors to look at", () => {
    expect(stepStates(facts({ game: game() })).tests.status).toBe("blocked");
    expect(
      stepStates(
        facts({
          game: game(),
          verifier: {
            verifierId: "v",
            gameId: GAME_ID,
            chainId: 7,
            version: 1,
            verifierClass: "replay",
            status: "submitted",
            moduleHash: "",
            testVectorsHash: "",
            abiVersion: 1,
            inputSchema: "",
            outputSchema: "",
            submittedBy: "",
            approvedAt: null,
            revokedAt: null,
          },
        }),
      ).tests.status,
    ).toBe("complete");
  });

  it("marks the three read-only steps as reference rather than done", () => {
    const states = stepStates(facts());
    for (const id of ["sdk", "events", "anchoring"] as const) {
      expect(states[id].status).toBe("reference");
    }
    // Signed in and owning the chain is two actions done; everything that touches the game still is not.
    expect(completedActionCount(states)).toBe(2);
  });

  it("counts only finished actions", () => {
    const states = stepStates(facts({ game: game(), configured: true, published: true }));
    expect(completedActionCount(states)).toBe(6);
    expect(nextActionableStep(states)).toBe("verifier");
  });

  it("never calls a failed read an absent game", () => {
    // The browser rehearsal found the page telling a developer to "register the game first" when the service had
    // simply not answered — a claim about their game made out of a failed request.
    const states = stepStates(facts({ catalogUnreadable: true }));
    expect(states.monitor.reason).toContain("could not be read");
    expect(states.monitor.reason).not.toContain("Register the game first");
    expect(states.game.reason).toContain("could not be read");
    // A step that is not blocked by the missing record keeps its own reason.
    expect(states.wallet.reason).not.toContain("could not be read");
  });

  it("reports an expired session as a failure that has to be re-proved", () => {
    const states = stepStates(facts({ sessionLive: false, sessionExpired: true }));
    expect(states.wallet.status).toBe("failed");
    expect(states.wallet.reason).toContain("re-proved");
  });
});

describe("the portal's query string", () => {
  it("keeps the keys an update does not mention", () => {
    // The bug this pins: selecting a chain wrote `chain`, then adopting the new game rebuilt the string from a
    // stale render snapshot and dropped `chain`, so a reload came back with a game and no chain.
    expect(mergePortalQuery("step=chain&chain=1", { game: "abc" })).toBe("step=chain&chain=1&game=abc");
  });

  it("replaces a key it does mention, and deletes the ones given null", () => {
    expect(mergePortalQuery("?step=game&chain=1&game=abc", { step: "publish", game: null })).toBe("step=publish&chain=1");
  });

  it("clearing the game leaves its chain", () => {
    // Selecting a chain writes `chain` and clears `game` in two updates; the second nearly shipped as
    // "delete chain as well", which is exactly the state a reload cannot recover from.
    const afterChain = mergePortalQuery("step=chain", { chain: "1", game: null });
    const afterClear = mergePortalQuery(afterChain, { game: null });
    expect(afterClear).toBe("step=chain&chain=1");
  });

  it("starts clean from an empty search string", () => {
    expect(mergePortalQuery("", { step: "wallet" })).toBe("step=wallet");
  });
});

const POOL = {
  game_id: GAME_ID,
  funded: 700,
  reserved: 200,
  paid: 100,
  withdrawn: 0,
  fees_reserved: 5,
  fees_paid: 3,
  available: 392,
};

describe("reading a reward pool", () => {
  it("keeps all eight columns, including the two fee columns available subtracts", () => {
    expect(normalizePool(POOL)).toEqual({
      gameId: GAME_ID,
      funded: 700,
      reserved: 200,
      paid: 100,
      withdrawn: 0,
      feesReserved: 5,
      feesPaid: 3,
      available: 392,
    });
  });

  it("refuses a pool with a column missing rather than defaulting it to zero", () => {
    // `fees_paid` is the column a five-column reading would drop. A zero there would print "available 392" beside
    // books that add up to 395 — the one mistake an owner funds a pool from.
    const withoutFeesPaid: Record<string, unknown> = { ...POOL };
    delete withoutFeesPaid.fees_paid;
    expect(normalizePool(withoutFeesPaid)).toBeNull();
    expect(normalizePool({ ...POOL, withdrawn: -1 })).toBeNull();
    expect(normalizePool({ ...POOL, game_id: "not-a-game" })).toBeNull();
    expect(normalizePool("not an object")).toBeNull();
  });

  it("accepts a pool that holds nothing, because zero is a number the service sent", () => {
    const empty = { ...POOL, funded: 0, reserved: 0, paid: 0, withdrawn: 0, fees_reserved: 0, fees_paid: 0, available: 0 };
    expect(normalizePool(empty)?.funded).toBe(0);
    expect(normalizePool(empty)?.available).toBe(0);
  });
});

/**
 * A policy row is the only evidence a proposal exists: the service has no route that reads one back, so the reply
 * to the proposal is all an operator ever sees. Dropping a field it cannot read, rather than defaulting it, is what
 * keeps a version number from being invented.
 */
const POLICY = {
  game_id: GAME_ID,
  version: 1,
  reward_units: 30,
  eligible_outcomes: "win",
  per_player_per_day: 1,
  per_game_per_day: 500,
  effective_from: 0,
  policy_hash: "ab".repeat(32),
  proposed_by: "cd".repeat(32),
  proposed_at: 1_764_000_000,
  status: "proposed",
  decided_by: null,
  decided_at: null,
  decision_note: null,
};

describe("reading a reward policy", () => {
  it("keeps the version, the status and every term the row carries", () => {
    expect(normalizePolicyRow(POLICY)).toEqual({
      gameId: GAME_ID,
      version: 1,
      rewardUnits: 30,
      eligibleOutcomes: "win",
      perPlayerPerDay: 1,
      perGamePerDay: 500,
      effectiveFrom: 0,
      policyHash: "ab".repeat(32),
      proposedBy: "cd".repeat(32),
      proposedAt: 1_764_000_000,
      status: "proposed",
      decidedBy: null,
      decidedAt: null,
      decisionNote: null,
    });
  });

  it("refuses a row with no version or no status, because those are what a decision route names", () => {
    const noVersion: Record<string, unknown> = { ...POLICY };
    delete noVersion.version;
    expect(normalizePolicyRow(noVersion)).toBeNull();
    expect(normalizePolicyRow({ ...POLICY, version: 0 })).toBeNull();
    expect(normalizePolicyRow({ ...POLICY, status: "" })).toBeNull();
    expect(normalizePolicyRow({ ...POLICY, reward_units: "thirty" })).toBeNull();
    expect(normalizePolicyRow({ ...POLICY, game_id: "not-a-game" })).toBeNull();
    expect(normalizePolicyRow("not an object")).toBeNull();
  });
});

describe("where the pool step stands", () => {
  const rewarding = () =>
    game({ tokenModel: "reward", adapterRef: "chess", name: "UltraChess", chainId: 3 });

  it("waits on the game and on the declaration before it waits on money", () => {
    expect(stepStates(facts()).pool.status).toBe("blocked");
    expect(stepStates(facts({ game: rewarding() })).pool.status).toBe("blocked");
  });

  it("says a game that declares no ULTRA needs no pool, rather than waiting forever", () => {
    // `none` is the default token model on a fresh record. Pending here would make `nextActionableStep` offer
    // funding to a game whose only correct action is none.
    const states = stepStates(facts({ game: game(), configured: true, poolFunded: false }));
    expect(states.pool.status).toBe("reference");
    expect(states.pool.reason).toContain("no ULTRA");
  });

  it("is Done once the service counts a deposit, and Next until then", () => {
    expect(stepStates(facts({ game: rewarding(), configured: true, poolFunded: false })).pool.status).toBe("pending");
    expect(stepStates(facts({ game: rewarding(), configured: true, poolFunded: true })).pool.status).toBe("complete");
  });

  it("does not read an unread pool as an unfunded one", () => {
    const unread = stepStates(facts({ game: rewarding(), configured: true, poolFunded: null }));
    expect(unread.pool.status).toBe("blocked");
    expect(unread.pool.reason).toContain("unknown");
  });

  it("blocks the pool when the catalog could not be read", () => {
    const unreadable = stepStates(facts({ game: rewarding(), configured: true, poolFunded: false, catalogUnreadable: true }));
    expect(unreadable.pool.status).toBe("blocked");
    expect(unreadable.pool.reason).toContain("could not be read");
  });

  it("asks for a sign-in rather than claiming the developer has no game", () => {
    // Signed out, there is no record and therefore no runtime id. The answer is "nobody told this page who you
    // are", not "you have not registered anything".
    const signedOut = stepStates(facts({ sessionLive: false, walletAddress: null, game: null }));
    expect(signedOut.pool.status).toBe("blocked");
    expect(signedOut.pool.reason).toContain("Sign in first");
  });
});

describe("what a refused claim says", () => {
  it("never passes a reused hash through as a game-id problem", () => {
    // `GamesError::Conflict` is coded `game_id_conflict` and is shared with a real id clash; raw, it points an
    // owner at the one field a reused hash has nothing to do with.
    const said = poolClaimRefusal("game id already exists", "game_id_conflict", GAME_ID);
    expect(said).toContain("already been claimed");
    expect(said).not.toContain(GAME_ID);
  });

  it("tells the two not_found cases apart: no game, and no transaction", () => {
    expect(poolClaimRefusal("the ledger has no such transaction", "not_found", GAME_ID)).toContain(
      "has no transaction with that hash",
    );
    expect(poolClaimRefusal("no such game", "not_found", GAME_ID)).toContain(GAME_ID);
  });

  it("separates a pending transfer from a malformed hash, which share invalid_request", () => {
    expect(poolClaimRefusal("that transaction is not confirmed yet", "invalid_request", GAME_ID)).toContain("pending");
    expect(poolClaimRefusal("tx_hash must be 64 lowercase hexadecimal characters", "invalid_request", GAME_ID)).toContain(
      "tx_hash must be 64 lowercase",
    );
  });

  it("names what a forbidden transfer got wrong, and keeps the service's words for anything unexpected", () => {
    expect(poolClaimRefusal("that transaction is not a transfer from you to the payout address", "forbidden", GAME_ID)).toContain(
      "both parties",
    );
    expect(poolClaimRefusal("something new happened", "a_code_from_the_future", GAME_ID)).toBe("something new happened");
  });
});
