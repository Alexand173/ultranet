import { describe, expect, it } from "vitest";
import {
  buildAdminDigest,
  buildConfigDigest,
  buildVerifierSubmitDigest,
  buildVerifierVectorsDigest,
  categoryProblem,
  descriptionProblem,
  endpointProblem,
  hashesForVector,
  nameProblem,
  nonceProblem,
  parseVectorDrafts,
  sha3Hex,
  tokenModelProblem,
  vectorSetProblems,
  vectorDraftProblem,
  VERIFIER_OUTPUT_BYTES,
  VECTOR_TEMPLATE,
} from "@/lib/games-admin";

/**
 * The canonical bytes are the whole contract between this page and the service, so they are pinned to values
 * produced by an implementation that shares no code with either side: a Python transcription of
 * `src/games/catalog.rs` and `src/games/verifier.rs`. `src/bin/ultranet-game-dev.rs` asserts the same constants
 * against the Rust functions, so a drift on any of the three sides fails a test rather than a user's signature.
 */

const NONCE = "0123456789abcdef0123456789abcdef";
const WHEN = 1_764_000_000;
const GAME = "0123456789abcdef0123456789abcdef";

function hexBytes(length: number, start = 0): string {
  return Array.from({ length }, (_, index) => (start + index) & 0xff)
    .map((byte) => byte.toString(16).padStart(2, "0"))
    .join("");
}

function bytesOf(value: string): Uint8Array {
  const pairs = value.match(/../g) ?? [];
  return Uint8Array.from(pairs.map((pair) => Number.parseInt(pair, 16)));
}

function hex(value: Uint8Array): string {
  return Array.from(value)
    .map((byte) => byte.toString(16).padStart(2, "0"))
    .join("");
}

describe("admin digests", () => {
  it("signs the v1 registration preimage the service hashes", () => {
    const digest = buildAdminDigest({
      action: "register",
      chainId: 7,
      gameId: "",
      name: "Neon Drift",
      description: "Racing on the AppChain",
      status: "",
      nonce: NONCE,
      timestamp: WHEN,
    });
    expect(hex(digest)).toBe("490adbb294683715894da041358e8f4296a09ae51015922095485667466db65b");
  });

  it("signs an update over the game id, which a registration could not", () => {
    const digest = buildAdminDigest({
      action: "update",
      chainId: 7,
      gameId: GAME,
      name: "Neon Drift",
      description: "Racing on the AppChain",
      status: "",
      nonce: NONCE,
      timestamp: WHEN,
    });
    expect(hex(digest)).toBe("5e786d87e945897248b43b77e8990b1e6349fa3d1ed21cef6e7b5c0763179798");
  });

  it("signs the v2 configuration preimage, endpoint included", () => {
    const digest = buildConfigDigest({
      action: "configure",
      chainId: 7,
      gameId: GAME,
      hostingModel: "owner_hosted",
      endpoint: "https://play.example.com",
      category: "racing",
      tokenModel: "none",
      published: "",
      nonce: NONCE,
      timestamp: WHEN,
    });
    expect(hex(digest)).toBe("2e70dd2ea5f139e0322fbfed0b8d169ccf72a0d0109c18e4b5f694b8978d96ae");
  });

  it("signs a publication over empty deployment fields", () => {
    const digest = buildConfigDigest({
      action: "publish",
      chainId: 7,
      gameId: GAME,
      published: "true",
      nonce: NONCE,
      timestamp: WHEN,
    });
    expect(hex(digest)).toBe("4c00e1b075ccfee40e3d7203cd6e5f6d36e5c77578f15cc53d637c9a33b70875");
  });

  it("gives the two publication directions different digests", () => {
    const publish = buildConfigDigest({ action: "publish", chainId: 7, gameId: GAME, published: "true", nonce: NONCE, timestamp: WHEN });
    const withdraw = buildConfigDigest({ action: "publish", chainId: 7, gameId: GAME, published: "false", nonce: NONCE, timestamp: WHEN });
    expect(hex(publish)).not.toBe(hex(withdraw));
  });

  it("separates v1 from v2, so a signature for one shape cannot verify the other", () => {
    const v1 = buildAdminDigest({ action: "register", chainId: 7, gameId: GAME, name: "x", description: "", status: "", nonce: NONCE, timestamp: WHEN });
    const v2 = buildConfigDigest({ action: "configure", chainId: 7, gameId: GAME, hostingModel: "", endpoint: "", category: "", tokenModel: "", published: "", nonce: NONCE, timestamp: WHEN });
    expect(hex(v1)).not.toBe(hex(v2));
  });

  it("length-prefixes by byte count, not character count", () => {
    // A name with an accent is two bytes in UTF-8. If the prefix counted characters, this would collide with the
    // equivalent ASCII string and the service would reject a signature this client thought was fine.
    const accented = buildAdminDigest({ action: "register", chainId: 7, gameId: "", name: "Café", description: "", status: "", nonce: NONCE, timestamp: WHEN });
    const plain = buildAdminDigest({ action: "register", chainId: 7, gameId: "", name: "Cafe", description: "", status: "", nonce: NONCE, timestamp: WHEN });
    expect(hex(accented)).not.toBe(hex(plain));
  });
});

describe("verifier digests", () => {
  // The bytes the vectors publish, and the hashes the service would hold for them. A vector hash is 32 bytes;
  // the expected *output* is 38. Keeping the two apart is the difference between a valid submission and one the
  // service refuses before it is stored.
  const alphaInput = hexBytes(32);
  const alphaOutput = hexBytes(38);
  const betaInput = hexBytes(32, 1);
  const betaOutput = hexBytes(38, 38);
  const alpha = {
    name: "alpha",
    inputHash: sha3Hex(bytesOf(alphaInput)),
    expectedOutputHash: sha3Hex(bytesOf(alphaOutput)),
  };
  const beta = {
    name: "beta",
    inputHash: sha3Hex(bytesOf(betaInput)),
    expectedOutputHash: sha3Hex(bytesOf(betaOutput)),
  };

  it("commits to the vectors in name order, whatever order they arrive in", () => {
    const forward = buildVerifierVectorsDigest([alpha, beta]);
    const reversed = buildVerifierVectorsDigest([beta, alpha]);
    expect(hex(forward)).toBe(hex(reversed));
    expect(hex(forward)).toBe("1fb5d18adf260e9e615ef06e78a5c0652da44a5930e2d2dcdffb44edd0614a94");
  });

  it("signs the submission preimage the service verifies", () => {
    const digest = buildVerifierSubmitDigest({
      gameId: GAME,
      chainId: 7,
      version: 1,
      moduleHash: sha3Hex(bytesOf(alphaInput)),
      abiVersion: 1,
      verifierClass: "replay",
      inputSchema: "result/v1",
      outputSchema: "outcome/v1",
      fuel: 10_000_000,
      memoryPages: 16,
      maxInputBytes: 4096,
      maxRunMs: 2000,
      vectors: [alpha, beta],
      nonce: NONCE,
      timestamp: WHEN,
    });
    expect(hex(digest)).toBe("60a67d35d70a4203e5f28509fd120edd07fc911ec59983685601ed26d2b94ab5");
  });

  it("changes when any limit changes", () => {
    const base = {
      gameId: GAME,
      chainId: 7,
      version: 1,
      moduleHash: hexBytes(32),
      abiVersion: 1,
      verifierClass: "replay" as const,
      inputSchema: "result/v1",
      outputSchema: "outcome/v1",
      fuel: 10_000_000,
      memoryPages: 16,
      maxInputBytes: 4096,
      maxRunMs: 2000,
      vectors: [alpha],
      nonce: NONCE,
      timestamp: WHEN,
    };
    const changed = buildVerifierSubmitDigest({ ...base, fuel: 10_000_001 });
    expect(hex(buildVerifierSubmitDigest(base))).not.toBe(hex(changed));
  });
});

describe("what a value must satisfy before it is signed", () => {
  it("refuses a nonce that is not 16-64 lowercase hex", () => {
    expect(nonceProblem(NONCE)).toBeNull();
    expect(nonceProblem("0123456789ABCDEF")).not.toBeNull();
    expect(nonceProblem("0123456789abcde")).not.toBeNull();
  });

  it("refuses a name that is empty, too long or carries control characters", () => {
    expect(nameProblem("Neon Drift")).toBeNull();
    expect(nameProblem("   ")).not.toBeNull();
    expect(nameProblem("x".repeat(65))).not.toBeNull();
    expect(nameProblem("bad\u0007name")).not.toBeNull();
  });

  it("refuses a description over 280 characters", () => {
    expect(descriptionProblem("x".repeat(280))).toBeNull();
    expect(descriptionProblem("x".repeat(281))).not.toBeNull();
  });

  it("mirrors the service's endpoint rules, including the ones that only matter at a launch", () => {
    expect(endpointProblem("https://play.example.com")).toBeNull();
    expect(endpointProblem("https://play.example.com:8443/game")).toBeNull();
    expect(endpointProblem("http://play.example.com")).not.toBeNull();
    expect(endpointProblem("https://user:pass@play.example.com")).not.toBeNull();
    expect(endpointProblem("https://play.example.com?x=1")).not.toBeNull();
    expect(endpointProblem("https://play.example.com#frag")).not.toBeNull();
    expect(endpointProblem("https://192.168.1.10")).not.toBeNull();
    expect(endpointProblem("https://localhost")).not.toBeNull();
    expect(endpointProblem("https://box.local")).not.toBeNull();
    expect(endpointProblem("https://box.internal")).not.toBeNull();
    expect(endpointProblem("https://intranet")).not.toBeNull();
    expect(endpointProblem("")).not.toBeNull();
  });

  it("rejects a port that cannot be a port", () => {
    expect(endpointProblem("https://play.example.com:0")).not.toBeNull();
    expect(endpointProblem("https://play.example.com:70000")).not.toBeNull();
    expect(endpointProblem("https://play.example.com:https")).not.toBeNull();
  });

  it("keeps the token model to the closed set", () => {
    expect(tokenModelProblem("entry_and_reward")).toBeNull();
    expect(tokenModelProblem("money")).not.toBeNull();
  });

  it("keeps the genre to the closed set", () => {
    expect(categoryProblem("racing")).toBeNull();
    expect(categoryProblem("shooter")).not.toBeNull();
  });
});

describe("test vectors", () => {
  it("computes the two hashes from the bytes rather than trusting a typed one", () => {
    const draft = { name: "alpha", input: "0102", expectedOutput: hexBytes(VERIFIER_OUTPUT_BYTES) };
    const hashes = hashesForVector(draft);
    expect(hashes?.inputHash).toBe(sha3Hex(new Uint8Array([1, 2])));
    expect(hashes?.expectedOutputHash).toBe(sha3Hex(bytesOf(hexBytes(VERIFIER_OUTPUT_BYTES))));
  });

  it("refuses an expected output that is not exactly the adapter's 38 bytes", () => {
    const short = { name: "alpha", input: "0102", expectedOutput: hexBytes(37) };
    expect(vectorDraftProblem(short, 4096)).toContain("exactly 38");
    const good = { name: "alpha", input: "0102", expectedOutput: hexBytes(38) };
    expect(vectorDraftProblem(good, 4096)).toBeNull();
  });

  it("refuses an input larger than the submission approves", () => {
    const draft = { name: "alpha", input: hexBytes(8), expectedOutput: hexBytes(38) };
    expect(vectorDraftProblem(draft, 4)).toContain("more than the 4");
  });

  it("refuses hex that is not bytes", () => {
    const odd = { name: "alpha", input: "abc", expectedOutput: hexBytes(38) };
    expect(vectorDraftProblem(odd, 4096)).not.toBeNull();
    const notHex = { name: "alpha", input: "zz", expectedOutput: hexBytes(38) };
    expect(vectorDraftProblem(notHex, 4096)).not.toBeNull();
  });

  it("refuses duplicate names and an empty set", () => {
    const one = { name: "alpha", input: "01", expectedOutput: hexBytes(38) };
    expect(vectorSetProblems([], { maxInputBytes: 4096 })[0]).toContain("at least one test vector");
    expect(vectorSetProblems([one, { ...one }], { maxInputBytes: 4096 }).join(" ")).toContain("share the name");
  });

  it("accepts a set in any order, because the commitment is taken over the sorted set", () => {
    const a = { name: "alpha", input: "01", expectedOutput: hexBytes(38) };
    const b = { name: "beta", input: "02", expectedOutput: hexBytes(38) };
    expect(vectorSetProblems([b, a], { maxInputBytes: 4096 })).toEqual([]);
  });

  it("reads the editor's JSON and says why when it cannot", () => {
    const parsed = parseVectorDrafts('[{"name":"alpha","input":"01","expected_output":"02"}]');
    expect(parsed.ok).toBe(true);
    if (parsed.ok) expect(parsed.drafts[0]).toEqual({ name: "alpha", input: "01", expectedOutput: "02" });

    expect(parseVectorDrafts("{").ok).toBe(false);
    expect(parseVectorDrafts("{}").ok).toBe(false);
    expect(parseVectorDrafts('[{"input":"01"}]').ok).toBe(false);
  });

  it("ships a template that parses, so the shape is never guessed at", () => {
    const parsed = parseVectorDrafts(VECTOR_TEMPLATE);
    expect(parsed.ok).toBe(true);
  });
});
