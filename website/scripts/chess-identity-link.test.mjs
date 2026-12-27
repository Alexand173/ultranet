import { spawn, spawnSync } from "node:child_process";
import { createServer } from "node:http";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

import {
  bytesToHex,
  CHESS_CHAIN_ID,
  CHESS_LISTING_ID,
  CHESS_OWNER_ADDRESS,
  CHESS_RUNTIME_ID,
  deriveKeyMaterial,
  deriveSeed,
  addressOf,
  identityDigest,
  identityPreimage,
  publishDigest,
  signDigest,
  verifyDigest,
} from "./chess-identity-link.mjs";

/** The BIP-39 test vector. Public by definition, so it can live in a test file. */
const TEST_PHRASE =
  "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";

const SCRIPT = fileURLToPath(new URL("./chess-identity-link.mjs", import.meta.url));

const VECTOR_ONE = {
  listingId: CHESS_LISTING_ID,
  runtimeId: CHESS_RUNTIME_ID,
  chainId: CHESS_CHAIN_ID,
  nonce: "00112233445566778899aabbccddeeff",
  timestamp: 1_797_800_000,
};

describe("identity digest", () => {
  // These two values are what `UltraNet::games::identity::identity_digest` printed for the same inputs, run
  // against the crate itself. If either one drifts, this client signs something the service will refuse.
  it("matches the Rust identity_digest byte for byte", () => {
    expect(bytesToHex(identityDigest(VECTOR_ONE))).toBe(
      "97ba7d28641782e7aa1a9b6f3627ee12dd61dbb04a8b38c04f8d538699c0fbf4",
    );
    expect(
      bytesToHex(identityDigest({ ...VECTOR_ONE, nonce: "abcdef0123456789", timestamp: 1_797_800_001 })),
    ).toBe("c84ced914ebeb753327117e236213a49843360982fcabf0306321404cd48e211");
  });

  it("hashes the domain raw and length-prefixes only the three strings", () => {
    const preimage = identityPreimage(VECTOR_ONE);
    // "Ultr" — a u32 length would put 0x1b here instead.
    expect(bytesToHex(preimage.subarray(0, 4))).toBe("556c7472");
    // 25-byte domain + 4+32 listing + 4+32 runtime + 4+32 nonce + 4 chain + 8 timestamp
    const DOMAIN = 25;
    const STRING = 36;
    expect(preimage.length).toBe(DOMAIN + STRING * 3 + 4 + 8);
    const chainAt = DOMAIN + STRING * 3;
    expect(bytesToHex(preimage.subarray(chainAt, chainAt + 4))).toBe("03000000");
    expect(preimage.length - (chainAt + 4)).toBe(8);
  });
});

/** The BIP-39 all-zero-entropy vector at 24 words: 23 x "abandon" plus "art". */
const TEST_PHRASE_24 = `${Array(23).fill("abandon").join(" ")} art`;

describe("wallet derivation", () => {
  it("derives the same seed the portal derives from a phrase", () => {
    // SHA3-256("UltraNet/Dilithium5/keygen/v1" ‖ BIP-39 seed), pinned.
    expect(bytesToHex(deriveSeed(TEST_PHRASE))).toBe(
      "86b21c2b9e5d6e4f6d71f324da1db33565ece8c86448a1eb1592a5271aae2847",
    );
  });

  it("accepts a 24-word phrase, because an owner's phrase is not always one this site made", () => {
    // BIP-39 defines 12, 15, 18, 21 and 24. This value is the same seed derivation, from the 24-word vector.
    expect(bytesToHex(deriveSeed(TEST_PHRASE_24))).toBe(
      "f0174cab9743adae7c3aa0acaf45ac368e96566419a43b9b5f9d276b9703061a",
    );
    const material = deriveKeyMaterial(deriveSeed(TEST_PHRASE_24));
    expect(addressOf(material.publicKey)).toBe(
      "d186a725a2dceee5db6f9a465d592372e052503cfc0adfe03c5f4bf800bbf422",
    );
    material.secretKey.fill(0);
    material.publicKey.fill(0);
  });

  it("normalises a phrase pasted with newlines, tabs and capitals", () => {
    const messy = `  ${TEST_PHRASE.toUpperCase().replaceAll(" ", "\n\t")}  `;
    expect(bytesToHex(deriveSeed(messy))).toBe(
      "86b21c2b9e5d6e4f6d71f324da1db33565ece8c86448a1eb1592a5271aae2847",
    );
  });

  it("refuses a 24-word phrase whose checksum is wrong, and a length BIP-39 does not define", () => {
    // 24 x "abandon" has a broken checksum; the extra word makes 13, which is not a phrase length at all.
    expect(() => deriveSeed(Array(24).fill("abandon").join(" "))).toThrow(/not a valid recovery phrase/);
    expect(() => deriveSeed(`${TEST_PHRASE} abandon`)).toThrow(/not a valid recovery phrase/);
    // The message must name the lengths rather than asserting 12, or an owner reads a mistyped word as a rule.
    expect(() => deriveSeed("not a phrase at all")).toThrow(/12, 15, 18, 21 or 24/);
  });

  it("turns a seed into the address the portal shows", () => {
    const pinned = deriveKeyMaterial(new Uint8Array(32).fill(7));
    expect(addressOf(pinned.publicKey)).toBe(
      "d691fb93257925854b32740ab9cd66e0affbfbdc651ce621a17cd6a7c80e8365",
    );
    expect(pinned.publicKey.length).toBe(2_592);
    expect(pinned.secretKey.length).toBe(4_896);

    const fromPhrase = deriveKeyMaterial(deriveSeed(TEST_PHRASE));
    expect(addressOf(fromPhrase.publicKey)).toBe(
      "225f3c24df3c9a598d8484def6572a12eebea04a5ba9aa0955062332f916d118",
    );
    expect(addressOf(fromPhrase.publicKey)).not.toBe(CHESS_OWNER_ADDRESS);
  });
});

describe("signature", () => {
  it("is accepted by the module's own verifier and refused when the digest changes", () => {
    const { publicKey, secretKey } = deriveKeyMaterial(deriveSeed(TEST_PHRASE));
    const digest = identityDigest(VECTOR_ONE);
    const signature = signDigest(digest, secretKey);

    expect(signature.length).toBe(4_627);
    expect(verifyDigest(signature, digest, publicKey)).toBe(true);

    const other = identityDigest({ ...VECTOR_ONE, timestamp: VECTOR_ONE.timestamp + 1 });
    expect(verifyDigest(signature, other, publicKey)).toBe(false);
  });
});

describe("publish digest", () => {
  // Printed by `UltraNet::games::catalog::config_digest` for the same inputs, run against the crate itself.
  it("matches the Rust config_digest for publish and unpublish", () => {
    const shared = {
      chainId: CHESS_CHAIN_ID,
      gameId: CHESS_LISTING_ID,
      nonce: "00112233445566778899aabbccddeeff",
      timestamp: 1_797_800_000,
    };
    expect(bytesToHex(publishDigest({ ...shared, published: true }))).toBe(
      "ad16606c1a223a4bb8878cb880b76f43e7f161257d32c48f7ca6105ac156a6d1",
    );
    expect(bytesToHex(publishDigest({ ...shared, published: false }))).toBe(
      "99948c509a08d4cc4b7f24789999d711ace80a8312b00eba9422ed3172555c3c",
    );
  });
});

describe("command line", () => {
  it("prints the address and refuses a phrase that is not the chain owner, without any request", () => {
    // Point the API at a closed port: if address mode touched the network, this would fail differently.
    const run = spawnSync(process.execPath, [SCRIPT, "address", "--api", "http://127.0.0.1:1"], {
      input: TEST_PHRASE,
      encoding: "utf8",
      timeout: 60_000,
    });

    expect(run.status).toBe(1);
    expect(run.stdout).toContain("225f3c24df3c9a598d8484def6572a12eebea04a5ba9aa0955062332f916d118");
    expect(run.stdout).toContain(CHESS_OWNER_ADDRESS);
    expect(run.stdout).toContain("NO");
    expect(run.stdout).not.toContain("POST");
    expect(`${run.stdout}${run.stderr}`).not.toContain("abandon");
  });

  it("signs nothing and sends nothing when link is asked for a foreign phrase", () => {
    const run = spawnSync(process.execPath, [SCRIPT, "link", "--api", "http://127.0.0.1:1"], {
      input: TEST_PHRASE,
      encoding: "utf8",
      timeout: 60_000,
    });

    expect(run.status).toBe(1);
    expect(run.stderr).toContain("not the owner of AppChain #3");
    expect(run.stdout).not.toContain("digest");
    expect(`${run.stdout}${run.stderr}`).not.toContain("fetch failed");
    expect(`${run.stdout}${run.stderr}`).not.toContain("abandon");
  });
});

function runCli(args, input) {
  return new Promise((resolve) => {
    const child = spawn(process.execPath, [SCRIPT, ...args], { stdio: ["pipe", "pipe", "pipe"] });
    let stdout = "";
    let stderr = "";
    child.stdout.on("data", (chunk) => (stdout += chunk));
    child.stderr.on("data", (chunk) => (stderr += chunk));
    child.on("close", (code) => resolve({ code, stdout, stderr }));
    child.stdin.end(input);
  });
}

/** A stand-in for the public API that answers the AppChain overview and records what was asked of it. */
async function withStub(run) {
  const requests = [];
  const server = createServer((request, response) => {
    requests.push(`${request.method} ${request.url}`);
    response.writeHead(200, { "Content-Type": "application/json" });
    response.end(
      JSON.stringify({
        success: true,
        chains: [{ id: 3, name: "Ultra Chess", owner: CHESS_OWNER_ADDRESS }],
      }),
    );
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address();
  try {
    return await run(`http://127.0.0.1:${port}`, requests);
  } finally {
    await new Promise((resolve) => server.close(resolve));
  }
}

describe("publish command", () => {
  it("asks the ledger who owns the chain and refuses a phrase that is not that owner", async () => {
    await withStub(async (api, requests) => {
      const run = await runCli(["publish", "--api", api], TEST_PHRASE);

      expect(run.code).toBe(1);
      expect(run.stderr).toContain("not the owner of AppChain #3");
      // The overview was read; the publication was never attempted.
      expect(requests).toEqual(["GET /api/appchain/overview"]);
      expect(run.stdout).not.toContain("digest");
      expect(`${run.stdout}${run.stderr}`).not.toContain("abandon");
    });
  });
});
