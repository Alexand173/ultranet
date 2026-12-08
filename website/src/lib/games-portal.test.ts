import { describe, expect, it } from "vitest";
import {
  mergePortalQuery,
  hasConfiguration,
  latestVerifier,
  normalizeAuditEntry,
  normalizeCatalogGame,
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
    catalogUnreadable: false,
    ...overrides,
  };
}

describe("the approved scope", () => {
  it("is twelve steps, in the order the plan names them", () => {
    expect(PORTAL_STEPS).toHaveLength(12);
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
      "monitor",
    ]);
    expect(PORTAL_STEPS.map((step) => step.number)).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
  });

  it("separates the seven steps that change something from the five that only report", () => {
    // Changing: wallet session, chain choice, registration, hosting, token model, verifier, publication.
    // Reporting: the SDK and events contracts, the vector results, anchoring and monitoring.
    expect(ACTION_STEP_COUNT).toBe(7);
    expect(PORTAL_STEPS.filter((step) => step.kind === "action")).toHaveLength(7);
    expect(PORTAL_STEPS.filter((step) => step.kind === "reference")).toHaveLength(2);
    expect(PORTAL_STEPS.filter((step) => step.kind === "status")).toHaveLength(3);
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
