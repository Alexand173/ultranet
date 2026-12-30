import { describe, expect, it, vi } from "vitest";
import {
  buildConfigureDeploymentBody,
  buildPoolFundingBody,
  buildPoolPolicyBody,
  buildPublishGameBody,
  buildRegisterGameBody,
  buildUpdateGameBody,
  buildVerifierSubmitBody,
  policySummary,
  policyTermsProblem,
  proofTimestampProblem,
  providerSigner,
  verifierCommitmentHex,
  type GameAdminSigner,
} from "@/lib/games-admin-signing";
import { MAX_VERIFIER_SUBMIT_BODY_BYTES, freshNonce, sha3Hex } from "@/lib/games-admin";
import type { UltraWalletProvider } from "@/lib/ultra-wallet";

/**
 * What leaves this page.
 *
 * Every body is checked for its exact key set, because the service's structs use `deny_unknown_fields`: one extra
 * key is a 400 and one missing key is a 400, and both are indistinguishable to a developer staring at
 * "invalid_request". The secret-key test is the security one: no body has a field a private key could travel in,
 * and the signer is handed a digest, never the material.
 */

const GAME = "0123456789abcdef0123456789abcdef";
const WHEN = 1_764_000_000;
const NONCE = "0123456789abcdef0123456789abcdef";
const PUBLIC_KEY = "ab".repeat(2_592);
const SIGNATURE = "cd".repeat(4_627);

/** A stand-in for the browser wallet: it signs nothing, and it records what it was asked to sign. */
function recordingSigner(): { signer: GameAdminSigner; digests: Uint8Array[] } {
  const digests: Uint8Array[] = [];
  return {
    digests,
    signer: async (digest) => {
      digests.push(Uint8Array.from(digest));
      return { publicKey: PUBLIC_KEY, signature: SIGNATURE };
    },
  };
}

describe("catalog bodies", () => {
  it("registers with exactly the fields the service accepts", async () => {
    const { signer, digests } = recordingSigner();
    const body = await buildRegisterGameBody(signer, { chainId: 7, name: "  Neon Drift ", description: " Racing ", nonce: NONCE, timestamp: WHEN });

    expect(Object.keys(body).sort()).toEqual(
      ["chain_id", "description", "name", "nonce", "public_key", "signature", "timestamp"].sort(),
    );
    expect(body.chain_id).toBe(7);
    expect(body.name).toBe("Neon Drift");
    expect(body.description).toBe("Racing");
    expect(digests).toHaveLength(1);
    expect(digests[0]).toHaveLength(32);
  });

  it("updates without a chain field, because the record already carries one", async () => {
    const { signer } = recordingSigner();
    const body = await buildUpdateGameBody(signer, { chainId: 7, gameId: GAME, name: "Neon Drift", description: "", nonce: NONCE, timestamp: WHEN });
    expect(Object.keys(body).sort()).toEqual(["description", "name", "nonce", "public_key", "signature", "timestamp"].sort());
  });

  it("configures an owner-hosted game with its endpoint", async () => {
    const { signer } = recordingSigner();
    const body = await buildConfigureDeploymentBody(signer, {
      chainId: 7,
      gameId: GAME,
      hostingModel: "owner_hosted",
      endpoint: " https://play.example.com ",
      category: "racing",
      tokenModel: "none",
      nonce: NONCE,
      timestamp: WHEN,
    });
    expect(Object.keys(body).sort()).toEqual(
      ["category", "endpoint", "hosting_model", "nonce", "public_key", "signature", "timestamp", "token_model"].sort(),
    );
    expect(body.endpoint).toBe("https://play.example.com");
    expect(body.hosting_model).toBe("owner_hosted");
  });

  it("sends a null endpoint for a game UltraNet hosts, never a stray one", async () => {
    const { signer } = recordingSigner();
    const body = await buildConfigureDeploymentBody(signer, {
      chainId: 7,
      gameId: GAME,
      hostingModel: "ultranet_hosted",
      endpoint: "https://leftover.example.com",
      category: "puzzle",
      tokenModel: "none",
      nonce: NONCE,
      timestamp: WHEN,
    });
    expect(body.endpoint).toBeNull();
  });

  it("publishes with a boolean and nothing else", async () => {
    const { signer } = recordingSigner();
    const published = await buildPublishGameBody(signer, { chainId: 7, gameId: GAME, published: true, nonce: NONCE, timestamp: WHEN });
    const withdrawn = await buildPublishGameBody(signer, { chainId: 7, gameId: GAME, published: false, nonce: NONCE, timestamp: WHEN });
    expect(Object.keys(published).sort()).toEqual(["nonce", "public_key", "published", "signature", "timestamp"].sort());
    expect(published.published).toBe(true);
    expect(withdrawn.published).toBe(false);
  });

  it("signs a different digest for every action, so one proof cannot be replayed as another", async () => {
    const { signer, digests } = recordingSigner();
    await buildRegisterGameBody(signer, { chainId: 7, name: "N", description: "", nonce: NONCE, timestamp: WHEN });
    await buildUpdateGameBody(signer, { chainId: 7, gameId: GAME, name: "N", description: "", nonce: NONCE, timestamp: WHEN });
    await buildConfigureDeploymentBody(signer, {
      chainId: 7,
      gameId: GAME,
      hostingModel: "ultranet_hosted",
      endpoint: "",
      category: "other",
      tokenModel: "none",
      nonce: NONCE,
      timestamp: WHEN,
    });
    await buildPublishGameBody(signer, { chainId: 7, gameId: GAME, published: true, nonce: NONCE, timestamp: WHEN });

    const seen = digests.map((digest) => sha3Hex(digest));
    expect(new Set(seen).size).toBe(seen.length);
  });

  it("generates a fresh nonce each time, so two clicks are two proofs", async () => {
    const { signer, digests } = recordingSigner();
    await buildRegisterGameBody(signer, { chainId: 7, name: "N", description: "", timestamp: WHEN });
    await buildRegisterGameBody(signer, { chainId: 7, name: "N", description: "", timestamp: WHEN });
    expect(sha3Hex(digests[0])).not.toBe(sha3Hex(digests[1]));
  });
});

/**
 * A claim is a signature over a transaction hash, so a mismatch here is not a 400 a developer can see — it is a
 * transfer that reached the payout address and a pool that stays at zero. The pinned digest below was computed
 * from `catalog::admin_digest` in `src/games/catalog.rs`, by transcribing its encoder field for field
 * (raw domain, lp(action), u32le(chain_id), lp of game_id/name/description/status/nonce, u64le(timestamp)) and
 * hashing the result, against the same inputs used in the test.
 */
describe("pool funding", () => {
  const TX = "ab".repeat(32);
  /**
   * The digest as it is signed. `sha3Hex` hashes its argument, so using it on a digest would compare the hash of a
   * hash — true for every digest, and therefore a pin that can never fail.
   */
  const digestHex = (bytes: Uint8Array): string =>
    Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");

  it("claims with exactly the fields `deny_unknown_fields` accepts", async () => {
    const { signer } = recordingSigner();
    const body = await buildPoolFundingBody(signer, { chainId: 7, gameId: GAME, txHash: TX, nonce: NONCE, timestamp: WHEN });

    expect(Object.keys(body).sort()).toEqual(["nonce", "public_key", "signature", "timestamp", "tx_hash"].sort());
    expect(body.tx_hash).toBe(TX);
  });

  it("signs the service's own bytes: the tx hash as name, description and status empty", async () => {
    const { signer, digests } = recordingSigner();
    await buildPoolFundingBody(signer, { chainId: 7, gameId: GAME, txHash: TX, nonce: NONCE, timestamp: WHEN });

    expect(digests).toHaveLength(1);
    expect(digestHex(digests[0])).toBe("5f93b5958ae7eb8d4e8580b82379a1e7ba4d8dbd20e3cb8a523f55f6a9444022");
  });

  it("trims the hash before signing, because the field is the hash itself", async () => {
    const { signer, digests } = recordingSigner();
    const body = await buildPoolFundingBody(signer, {
      chainId: 7,
      gameId: GAME,
      txHash: `  ${TX}\n`,
      nonce: NONCE,
      timestamp: WHEN,
    });
    expect(body.tx_hash).toBe(TX);
    // The unpadded string must sign the same bytes, or the hash that reached the ledger is not the hash the
    // service authorizes.
    expect(digestHex(digests[0])).toBe("5f93b5958ae7eb8d4e8580b82379a1e7ba4d8dbd20e3cb8a523f55f6a9444022");
  });

  it("refuses a malformed hash before the wallet is asked to sign", async () => {
    const rejected: [string, string][] = [
      ["uppercase", "AB".repeat(32)],
      ["too short", "ab".repeat(31)],
      ["too long", "ab".repeat(33)],
      ["not hex", "zz".repeat(32)],
      ["empty", ""],
    ];
    for (const [why, txHash] of rejected) {
      const { signer, digests } = recordingSigner();
      await expect(
        buildPoolFundingBody(signer, { chainId: 7, gameId: GAME, txHash, nonce: NONCE, timestamp: WHEN }),
        why,
      ).rejects.toThrow("Transaction hash must be 64 lowercase hexadecimal characters.");
      // Nothing was signed: a proof is only made for a value the service would accept.
      expect(digests, why).toHaveLength(0);
    }
  });

  it("cannot be replayed as a different deposit, and two deposits cannot share a proof", async () => {
    const { signer, digests } = recordingSigner();
    await buildPoolFundingBody(signer, { chainId: 7, gameId: GAME, txHash: TX, nonce: NONCE, timestamp: WHEN });
    await buildPoolFundingBody(signer, { chainId: 7, gameId: GAME, txHash: "cd".repeat(32), nonce: NONCE, timestamp: WHEN });
    await buildPublishGameBody(signer, { chainId: 7, gameId: GAME, published: true, nonce: NONCE, timestamp: WHEN });

    expect(new Set(digests.map((digest) => sha3Hex(digest))).size).toBe(3);
  });
});

/**
 * A proposal signs a pipe-joined summary, so a formatting slip is invisible in the UI and fatal at the service: a
 * digest built from `30|win|1|500|0` is the *only* one `policy_propose` accepts for those terms, and anything else
 * comes back `proof_invalid` — the same code a wrong key produces.
 *
 * The pinned values were computed twice, independently: once by transcribing `catalog::admin_digest` here, once by
 * running `scripts/pool-admin-sign.py`'s own `admin_digest`/`summary_of` over the same inputs. Two transcriptions
 * that agree are evidence; one transcription pinning itself is not.
 */
describe("reward policy proposals", () => {
  const TERMS = {
    rewardUnits: 30,
    eligibleOutcomes: "win" as const,
    perPlayerPerDay: 1,
    perGamePerDay: 500,
    effectiveFrom: 0,
  };
  const RUNTIME = "7a358592d71c98b2d4682f4fda79ebbe";
  const digestHex = (bytes: Uint8Array): string =>
    Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");

  it("proposes with exactly the nine fields `deny_unknown_fields` accepts", async () => {
    const { signer } = recordingSigner();
    const body = await buildPoolPolicyBody(signer, {
      chainId: 7,
      gameId: GAME,
      terms: TERMS,
      nonce: NONCE,
      timestamp: WHEN,
    });

    expect(Object.keys(body).sort()).toEqual(
      [
        "eligible_outcomes",
        "effective_from",
        "nonce",
        "per_game_per_day",
        "per_player_per_day",
        "public_key",
        "reward_units",
        "signature",
        "timestamp",
      ].sort(),
    );
    expect(body.reward_units).toBe(30);
    expect(body.per_game_per_day).toBe(500);
    expect(body.effective_from).toBe(0);
  });

  it("signs the service's own bytes: the terms summary as name, description and status empty", async () => {
    const { signer, digests } = recordingSigner();
    await buildPoolPolicyBody(signer, { chainId: 7, gameId: GAME, terms: TERMS, nonce: NONCE, timestamp: WHEN });

    expect(digests).toHaveLength(1);
    expect(digestHex(digests[0])).toBe("2038c3679c36c403aaf9d985d0501d957b5b6ddb5a4ccf10658a8464f233bbb3");
  });

  it("signs the runtime id and chain 1 for the Grid pool as it is deployed", async () => {
    const { signer, digests } = recordingSigner();
    await buildPoolPolicyBody(signer, { chainId: 1, gameId: RUNTIME, terms: TERMS, nonce: NONCE, timestamp: WHEN });

    expect(digestHex(digests[0])).toBe("c28e33a818d84a734ae1a489908d79f570fc368288fbe084f1804f0bc03988ef");
  });

  it("writes the summary plainly: decimals joined by pipes, with no grouping or padding", () => {
    expect(policySummary(TERMS)).toBe("30|win|1|500|0");
    expect(policySummary({ ...TERMS, eligibleOutcomes: "tie" })).toBe("30|tie|1|500|0");
    expect(policySummary({ ...TERMS, eligibleOutcomes: "win,tie" })).toBe("30|win,tie|1|500|0");
    expect(policySummary({ ...TERMS, rewardUnits: 1000, perGamePerDay: 10000 })).toBe("1000|win|1|10000|0");
    // The default is 0 rather than "now": an omitted effective time must not make the two sides disagree.
    expect(policySummary({ rewardUnits: 30, eligibleOutcomes: "win", perPlayerPerDay: 1, perGamePerDay: 500 })).toBe(
      "30|win|1|500|0",
    );
  });

  it("names the limit that was crossed, in the service's own numbers", () => {
    expect(policyTermsProblem(TERMS)).toBeNull();
    expect(policyTermsProblem({ ...TERMS, rewardUnits: 1001 })).toBe("The reward must be 1 to 1000 base units.");
    expect(policyTermsProblem({ ...TERMS, perPlayerPerDay: 11 })).toBe("Rewards per player per day must be 1 to 10.");
    expect(policyTermsProblem({ ...TERMS, perGamePerDay: 10_001 })).toBe(
      "Rewards per game per day must be 1 to 10000.",
    );
    expect(policyTermsProblem({ ...TERMS, rewardUnits: Number.NaN })).toContain("whole number");
  });

  it("refuses terms the platform ceilings exclude, before the wallet is asked to sign", async () => {
    const rejected: [string, Record<string, unknown>][] = [
      ["zero units", { rewardUnits: 0 }],
      ["units above 1000", { rewardUnits: 1001 }],
      ["fractional units", { rewardUnits: 30.5 }],
      ["zero per player", { perPlayerPerDay: 0 }],
      ["per player above 10", { perPlayerPerDay: 11 }],
      ["zero per game", { perGamePerDay: 0 }],
      ["per game above 10000", { perGamePerDay: 10_001 }],
    ];
    for (const [why, override] of rejected) {
      const { signer, digests } = recordingSigner();
      await expect(
        buildPoolPolicyBody(signer, {
          chainId: 7,
          gameId: GAME,
          terms: { ...TERMS, ...(override as object) } as typeof TERMS,
          nonce: NONCE,
          timestamp: WHEN,
        }),
        why,
      ).rejects.toThrow();
      expect(digests, why).toHaveLength(0);
    }
  });

  it("cannot be replayed as a funding claim, and two versions cannot share a proof", async () => {
    const { signer, digests } = recordingSigner();
    await buildPoolPolicyBody(signer, { chainId: 7, gameId: GAME, terms: TERMS, nonce: NONCE, timestamp: WHEN });
    await buildPoolPolicyBody(signer, {
      chainId: 7,
      gameId: GAME,
      terms: { ...TERMS, rewardUnits: 31 },
      nonce: NONCE,
      timestamp: WHEN,
    });
    await buildPoolFundingBody(signer, { chainId: 7, gameId: GAME, txHash: "ab".repeat(32), nonce: NONCE, timestamp: WHEN });

    expect(new Set(digests.map((digest) => sha3Hex(digest))).size).toBe(3);
  });
});

describe("verifier submissions", () => {
  const vectors = [
    { name: "beta", input_hash: sha3Hex(new Uint8Array([2])), expected_output_hash: sha3Hex(new Uint8Array(38)), input: "02", expected_output: "00".repeat(38) },
    { name: "alpha", input_hash: sha3Hex(new Uint8Array([1])), expected_output_hash: sha3Hex(new Uint8Array(38)), input: "01", expected_output: "00".repeat(38) },
  ];

  it("lists vectors in ascending name order, as the commitment requires", async () => {
    const { signer } = recordingSigner();
    const body = await buildVerifierSubmitBody(signer, {
      gameId: GAME,
      chainId: 7,
      version: 1,
      moduleHash: sha3Hex(new Uint8Array(64)),
      abiVersion: 1,
      verifierClass: "replay",
      inputSchema: "result/v1",
      outputSchema: "outcome/v1",
      limits: { fuel: 10_000_000, memoryPages: 16, maxInputBytes: 4096, maxRunMs: 2000 },
      vectors,
      nonce: NONCE,
      timestamp: WHEN,
    });
    expect(body.test_vectors.map((vector) => vector.name)).toEqual(["alpha", "beta"]);
    expect(Object.keys(body).sort()).toEqual(
      [
        "game_id",
        "chain_id",
        "version",
        "module_hash",
        "abi_version",
        "verifier_class",
        "input_schema",
        "output_schema",
        "fuel",
        "memory_pages",
        "max_input_bytes",
        "max_run_ms",
        "test_vectors",
        "nonce",
        "timestamp",
        "public_key",
        "signature",
      ].sort(),
    );
  });

  it("commits to the same set whatever order it is handed", () => {
    const commitments = vectors.map((vector) => ({
      name: vector.name,
      inputHash: vector.input_hash,
      expectedOutputHash: vector.expected_output_hash,
    }));
    const reversed = [...commitments].reverse();
    expect(verifierCommitmentHex(commitments)).toBe(verifierCommitmentHex(reversed));
  });

  it("keeps the body under the service's 2 MiB limit for a realistic submission", async () => {
    const { signer } = recordingSigner();
    const body = await buildVerifierSubmitBody(signer, {
      gameId: GAME,
      chainId: 7,
      version: 1,
      moduleHash: sha3Hex(new Uint8Array(64)),
      abiVersion: 1,
      verifierClass: "replay",
      inputSchema: "result/v1",
      outputSchema: "outcome/v1",
      limits: { fuel: 10_000_000, memoryPages: 16, maxInputBytes: 4096, maxRunMs: 2000 },
      vectors,
      nonce: NONCE,
      timestamp: WHEN,
    });
    expect(JSON.stringify(body).length).toBeLessThan(MAX_VERIFIER_SUBMIT_BODY_BYTES);
  });
});

describe("the key never travels", () => {
  it("puts no secret material in any body it builds", async () => {
    const secret = "secret-material-that-must-never-be-sent";
    const { signer } = recordingSigner();
    const bodies = [
      await buildRegisterGameBody(signer, { chainId: 7, name: "N", description: "", nonce: NONCE, timestamp: WHEN }),
      await buildUpdateGameBody(signer, { chainId: 7, gameId: GAME, name: "N", description: "", nonce: NONCE, timestamp: WHEN }),
      await buildConfigureDeploymentBody(signer, {
        chainId: 7,
        gameId: GAME,
        hostingModel: "ultranet_hosted",
        endpoint: "",
        category: "other",
        tokenModel: "none",
        nonce: NONCE,
        timestamp: WHEN,
      }),
      await buildPublishGameBody(signer, { chainId: 7, gameId: GAME, published: true, nonce: NONCE, timestamp: WHEN }),
    ];
    for (const body of bodies) {
      const text = JSON.stringify(body);
      expect(text).not.toContain(secret);
      expect(Object.keys(body)).not.toContain("secret_key");
      expect(Object.keys(body)).not.toContain("seed");
      expect(Object.keys(body)).not.toContain("password");
    }
  });

  it("asks the wallet for a 32-byte digest and nothing else", async () => {
    // The parameter is typed only so the mock matches the provider's signature; the body ignores it, and the
    // assertion below reads what was sent from the mock's own call log.
    const request = vi.fn(async (sent: Parameters<UltraWalletProvider["request"]>[0]) => {
      void sent;
      return { public_key: PUBLIC_KEY, signature: SIGNATURE };
    });
    const provider: UltraWalletProvider = { request };
    const signer = providerSigner(provider);
    const signature = await signer(new Uint8Array(32).fill(7));

    expect(signature).toEqual({ publicKey: PUBLIC_KEY, signature: SIGNATURE });
    const call = request.mock.calls[0][0] as unknown as { method: string; params: Record<string, unknown> };
    expect(call.method).toBe("ultranet_signGameAdmin");
    expect(Object.keys(call.params)).toEqual(["digest"]);
    expect((call.params.digest as number[]).length).toBe(32);
  });

  it("refuses a wallet that answers in a shape it cannot read", async () => {
    const provider: UltraWalletProvider = { request: async () => ({ public_key: 1, signature: 2 }) };
    await expect(providerSigner(provider)(new Uint8Array(32))).rejects.toThrow(/cannot read/);
  });
});

describe("clock skew", () => {
  it("refuses to sign outside the five-minute window the service accepts", () => {
    expect(proofTimestampProblem(WHEN, WHEN)).toBeNull();
    expect(proofTimestampProblem(WHEN, WHEN + 301)).toContain("clock");
    expect(proofTimestampProblem(WHEN, WHEN - 299)).toBeNull();
  });
});

describe("nonces", () => {
  it("are 32 lowercase hex characters, the shape a client this repository ships uses", () => {
    const nonce = freshNonce();
    expect(nonce).toMatch(/^[0-9a-f]{32}$/);
    expect(freshNonce()).not.toBe(nonce);
  });
});
