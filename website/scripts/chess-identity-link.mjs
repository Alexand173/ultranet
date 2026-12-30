#!/usr/bin/env node
/**
 * Link the Ultra Chess catalog listing to its built-in runtime, signed by the owner's own wallet.
 *
 * The wallet this uses is the one the portal already uses: a 12-word recovery phrase, the same
 * `UltraNet/Dilithium5/keygen/v1` seed derivation, and the same `ultra-dilithium5.wasm` binary that
 * `website/src/lib/dilithium-wasm.ts` loads in the browser. Nothing here is a second key format — the phrase
 * produces the same key pair, and therefore the same address, that the portal would produce.
 *
 * Two commands, deliberately separate:
 *
 *   node scripts/chess-identity-link.mjs address     prove the phrase belongs to the chain owner, no network
 *   node scripts/chess-identity-link.mjs link        sign the link and POST it, only if that proof passed
 *   node scripts/chess-identity-link.mjs publish     list the game for players (--unpublish to withdraw it)
 *
 * The phrase is read from standard input, hidden when it is a terminal, and is never printed, logged, passed as
 * an argument, or written to a file. Only the address, the digest, the public key and the signature ever appear
 * on screen; all of those are public.
 */

import { randomBytes } from "node:crypto";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { mnemonicToSeedSync, validateMnemonic } from "@scure/bip39";
import { wordlist } from "@scure/bip39/wordlists/english.js";
import { sha3_256 } from "@noble/hashes/sha3.js";
import { createInterface } from "node:readline/promises";

/** The domain the portal hashes the BIP-39 seed under. Verbatim from `wallet-crypto.ts`. */
const KEY_DERIVATION_DOMAIN = new TextEncoder().encode("UltraNet/Dilithium5/keygen/v1");

/** The domain `identity_digest` hashes first, raw and un-prefixed. */
export const IDENTITY_DOMAIN = "UltraNet/game-identity/v1";

/** The v2 admin domain: deployment and publication. Separate from v1, as `config_digest` documents. */
export const PUBLISH_DOMAIN = "UltraNet/game-admin/v2";

export const CHESS_LISTING_ID = "3ad5f0381149fa50cf608fa87c4e5b48";
export const CHESS_RUNTIME_ID = "530bc94d06453de7d659cf0c5ca53487";
export const CHESS_CHAIN_ID = 3;
/** The owner of AppChain #3, and the address that registered the listing. Both are checked by the service. */
export const CHESS_OWNER_ADDRESS =
  "7d2cd1cc30c1088e0382b040c8b3832acf9e45feae88624d06c42cd3f9d9388e";

export const DEFAULT_API = "https://ultranetwork.cc";

const PUBLIC_KEY_BYTES = 2_592;
const SECRET_KEY_BYTES = 4_896;
const SIGNATURE_BYTES = 4_627;
const STACK_POINTER = 8 * 1024 * 1024;

const WASM_PATH = fileURLToPath(new URL("../public/crypto/ultra-dilithium5.wasm", import.meta.url));

export function bytesToHex(bytes) {
  let result = "";
  for (const byte of bytes) result += byte.toString(16).padStart(2, "0");
  return result;
}

function concat(...parts) {
  const total = parts.reduce((sum, part) => sum + part.length, 0);
  const out = new Uint8Array(total);
  let offset = 0;
  for (const part of parts) {
    out.set(part, offset);
    offset += part.length;
  }
  return out;
}

function normalizePhrase(phrase) {
  return phrase.trim().toLowerCase().split(/\s+/).join(" ");
}

/**
 * The 32 bytes the wallet was built from: `SHA3-256(domain ‖ BIP-39 seed)`.
 *
 * Identical to `deriveDilithiumSeedFromPhrase` in `wallet-crypto.ts`. Any deviation here would produce a
 * different key pair and a different address, which is why the address is printed before anything is signed.
 *
 * This validates any BIP-39 length (12, 15, 18, 21, 24), deliberately, while the website's
 * `isRecoveryPhraseValid` accepts 12 only. That is not an inconsistency: the site generates the wallets it
 * creates by policy at 12 words, and this tool has to read a phrase an owner already holds — today the phone's,
 * which its `createRecoveryPhrase` builds from 128 bits of entropy and so is 12 as well. Narrowing here would
 * refuse phrases this repository never issued; widening the site's rule is a product decision, not a fix.
 */
export function deriveSeed(phrase) {
  const normalized = normalizePhrase(phrase);
  if (!validateMnemonic(normalized, wordlist)) {
    // BIP-39 defines 12, 15, 18, 21 and 24 words, and `validateMnemonic` enforces all five with the checksum.
    // The message used to say "12-word", which reported a mistyped word as a length rule — and would have read
    // as a refusal to an owner whose phrase is a perfectly valid 24 words.
    throw new Error(
      "That is not a valid recovery phrase. A BIP-39 phrase is 12, 15, 18, 21 or 24 words from the English " +
        "wordlist with a valid checksum; check for a mistyped or transposed word.",
    );
  }
  const bip39Seed = mnemonicToSeedSync(normalized);
  try {
    return sha3_256(concat(KEY_DERIVATION_DOMAIN, bip39Seed));
  } finally {
    bip39Seed.fill(0);
  }
}

let context;

function exportsOf() {
  if (!context) {
    const bytes = readFileSync(WASM_PATH);
    const instance = new WebAssembly.Instance(new WebAssembly.Module(bytes), {});
    const exports = instance.exports;
    if (
      exports.ultra_public_key_bytes() !== PUBLIC_KEY_BYTES ||
      exports.ultra_secret_key_bytes() !== SECRET_KEY_BYTES ||
      exports.ultra_signature_bytes() !== SIGNATURE_BYTES
    ) {
      throw new Error("The Dilithium-5 module has incompatible byte sizes.");
    }
    exports.__stack_pointer.value = STACK_POINTER;
    context = exports;
  }
  return context;
}

function memory(exports) {
  return new Uint8Array(exports.memory.buffer);
}

/** The key pair the wallet would hold for `seed`, from the same module the browser signs with. */
export function deriveKeyMaterial(seed) {
  if (seed.length !== 32) throw new Error("A wallet seed must contain 32 bytes.");
  const exports = exportsOf();
  exports.ultra_reset_heap();
  const seedPointer = exports.malloc(32);
  const publicKeyPointer = exports.malloc(PUBLIC_KEY_BYTES);
  const secretKeyPointer = exports.malloc(SECRET_KEY_BYTES);
  memory(exports).set(seed, seedPointer);
  try {
    if (exports.ultra_keypair(seedPointer, publicKeyPointer, secretKeyPointer) !== 0) {
      throw new Error("Dilithium-5 key generation failed.");
    }
    return {
      publicKey: new Uint8Array(
        memory(exports).subarray(publicKeyPointer, publicKeyPointer + PUBLIC_KEY_BYTES),
      ),
      secretKey: new Uint8Array(
        memory(exports).subarray(secretKeyPointer, secretKeyPointer + SECRET_KEY_BYTES),
      ),
    };
  } finally {
    const bytes = memory(exports);
    bytes.fill(0, seedPointer, seedPointer + 32);
    bytes.fill(0, secretKeyPointer, secretKeyPointer + SECRET_KEY_BYTES);
  }
}

export function addressOf(publicKey) {
  return bytesToHex(sha3_256(publicKey));
}

export function signDigest(digest, secretKey) {
  if (digest.length !== 32) throw new Error("A game-administration proof signs a 32-byte digest.");
  const exports = exportsOf();
  exports.ultra_reset_heap();
  const messagePointer = exports.malloc(32);
  const secretKeyPointer = exports.malloc(SECRET_KEY_BYTES);
  const signaturePointer = exports.malloc(SIGNATURE_BYTES);
  memory(exports).set(digest, messagePointer);
  memory(exports).set(secretKey, secretKeyPointer);
  try {
    if (exports.ultra_sign(messagePointer, 32, secretKeyPointer, signaturePointer) !== 0) {
      throw new Error("Dilithium-5 signing failed.");
    }
    return new Uint8Array(memory(exports).subarray(signaturePointer, signaturePointer + SIGNATURE_BYTES));
  } finally {
    const bytes = memory(exports);
    bytes.fill(0, messagePointer, messagePointer + 32);
    bytes.fill(0, secretKeyPointer, secretKeyPointer + SECRET_KEY_BYTES);
  }
}

/** The module's own verifier, so a signature is proved by the same code that made it. */
export function verifyDigest(signature, digest, publicKey) {
  const exports = exportsOf();
  exports.ultra_reset_heap();
  const signaturePointer = exports.malloc(signature.length);
  const messagePointer = exports.malloc(digest.length);
  const publicKeyPointer = exports.malloc(publicKey.length);
  memory(exports).set(signature, signaturePointer);
  memory(exports).set(digest, messagePointer);
  memory(exports).set(publicKey, publicKeyPointer);
  return (
    exports.ultra_verify(
      signaturePointer,
      signature.length,
      messagePointer,
      digest.length,
      publicKeyPointer,
    ) === 0
  );
}

function appendU32LE(out, value) {
  out.push(value & 255, (value >>> 8) & 255, (value >>> 16) & 255, (value >>> 24) & 255);
}

function appendU64LE(out, value) {
  let remaining = BigInt(value);
  for (let index = 0; index < 8; index++) {
    out.push(Number(remaining & 255n));
    remaining >>= 8n;
  }
}

function appendLengthPrefixed(out, value) {
  const bytes = new TextEncoder().encode(value);
  appendU32LE(out, bytes.length);
  out.push(...bytes);
}

/**
 * The exact bytes `identity::identity_digest` hashes.
 *
 * The domain is written raw; the listing, the runtime and the nonce are length-prefixed with a u32, then the
 * chain and the timestamp follow as little-endian integers. One byte out of order signs a proof no service
 * accepts, so this layout is pinned by a test against the Rust implementation's own output.
 */
export function identityPreimage({ listingId, runtimeId, chainId, nonce, timestamp }) {
  const out = [...new TextEncoder().encode(IDENTITY_DOMAIN)];
  appendLengthPrefixed(out, listingId);
  appendLengthPrefixed(out, runtimeId);
  appendLengthPrefixed(out, nonce);
  appendU32LE(out, chainId);
  appendU64LE(out, timestamp);
  return new Uint8Array(out);
}

export function identityDigest(params) {
  return sha3_256(identityPreimage(params));
}

/** The body the route accepts, with every field the service's `deny_unknown_fields` struct declares. */
export function buildSignedIdentityBody(publicKey, secretKey, { nonce, timestamp }) {
  const digest = identityDigest({
    listingId: CHESS_LISTING_ID,
    runtimeId: CHESS_RUNTIME_ID,
    chainId: CHESS_CHAIN_ID,
    nonce,
    timestamp,
  });
  try {
    return {
      digest,
      body: {
        listing_id: CHESS_LISTING_ID,
        runtime_id: CHESS_RUNTIME_ID,
        chain_id: CHESS_CHAIN_ID,
        nonce,
        timestamp,
        public_key: bytesToHex(publicKey),
        signature: bytesToHex(signDigest(digest, secretKey)),
      },
    };
  } finally {
    digest.fill(0);
  }
}

/**
 * The exact bytes `catalog::config_digest` hashes for a publication.
 *
 * The v2 layout is not the identity layout: the domain is followed by the action, the chain, then seven
 * length-prefixed strings of which five are empty for a publication, and the timestamp. Pinned by a test
 * against the Rust output, because a publication the service refuses is a game that stays invisible.
 */
export function publishPreimage({ chainId, gameId, published, nonce, timestamp }) {
  const out = [...new TextEncoder().encode(PUBLISH_DOMAIN)];
  appendLengthPrefixed(out, "publish");
  appendU32LE(out, chainId);
  for (const field of [gameId, "", "", "", "", published ? "true" : "false", nonce]) {
    appendLengthPrefixed(out, field);
  }
  appendU64LE(out, timestamp);
  return new Uint8Array(out);
}

export function publishDigest(params) {
  return sha3_256(publishPreimage(params));
}

/** `POST /api/games/catalog/{id}/publish` body: exactly the five fields `PublishBody` declares. */
export function buildSignedPublishBody(publicKey, secretKey, { chainId, gameId, published, nonce, timestamp }) {
  const digest = publishDigest({ chainId, gameId, published, nonce, timestamp });
  try {
    return {
      digest,
      body: {
        nonce,
        published,
        timestamp,
        public_key: bytesToHex(publicKey),
        signature: bytesToHex(signDigest(digest, secretKey)),
      },
    };
  } finally {
    digest.fill(0);
  }
}

/** Who the ledger says owns `chainId`, read from the same overview the portal uses. */
async function chainOwner(api, chainId) {
  const response = await fetch(`${api.replace(/\/$/, "")}/api/appchain/overview`);
  if (!response.ok) throw new Error(`the AppChain overview could not be read (${response.status})`);
  const payload = await response.json();
  const chain = (payload.chains ?? []).find((entry) => entry.id === chainId);
  if (!chain || typeof chain.owner !== "string") {
    throw new Error(`AppChain #${chainId} is not on the ledger, so nothing was signed`);
  }
  return chain.owner.toLowerCase();
}

/** Read the phrase without echoing it. A terminal gets hidden input; a pipe is read as-is. */
async function readPhrase() {
  if (!process.stdin.isTTY) {
    let data = "";
    for await (const chunk of process.stdin) data += chunk;
    return data;
  }
  const prompt = createInterface({ input: process.stdin, output: process.stdout, terminal: true });
  prompt._writeToOutput = () => {};
  process.stdout.write("Recovery phrase (input is hidden): ");
  try {
    return await prompt.question("");
  } finally {
    prompt.close();
    process.stdout.write("\n");
  }
}

function usage() {
  return [
    "usage:",
    "  node scripts/chess-identity-link.mjs address            prove the phrase is the chain owner (no network)",
    "  node scripts/chess-identity-link.mjs link [--api URL]   sign the link and POST it, after that proof",
    "  node scripts/chess-identity-link.mjs publish [--game ID] [--chain N] [--unpublish] [--api URL]",
  ].join("\n");
}

async function main(argv) {
  const mode = argv[0];
  if (mode !== "address" && mode !== "link" && mode !== "publish") {
    console.error(usage());
    return 2;
  }
  const apiAt = argv.indexOf("--api");
  const api = apiAt === -1 ? DEFAULT_API : argv[apiAt + 1];
  if (!api) {
    console.error(usage());
    return 2;
  }

  const phrase = await readPhrase();
  const material = deriveKeyMaterial(deriveSeed(phrase));
  const address = addressOf(material.publicKey);
  const owned = address === CHESS_OWNER_ADDRESS;

  if (mode === "address") {
    // No request is made here, deliberately: proving the key must be possible with no network at all.
    console.log(`wallet address  ${address}`);
    console.log(`chain #3 owner  ${CHESS_OWNER_ADDRESS}`);
    console.log(owned ? "match           yes" : "match           NO — this phrase is not the chain owner");
    material.secretKey.fill(0);
    material.publicKey.fill(0);
    return owned ? 0 : 1;
  }

  if (mode === "publish") {
    const gameAt = argv.indexOf("--game");
    const gameId = gameAt === -1 ? CHESS_LISTING_ID : argv[gameAt + 1];
    const chainAt = argv.indexOf("--chain");
    const chainId = chainAt === -1 ? CHESS_CHAIN_ID : Number(argv[chainAt + 1]);
    const published = !argv.includes("--unpublish");

    const wipe = () => {
      material.secretKey.fill(0);
      material.publicKey.fill(0);
    };

    if (!/^[0-9a-f]{32}$/.test(gameId ?? "") || !Number.isInteger(chainId) || chainId < 1) {
      wipe();
      console.error(usage());
      return 2;
    }

    // Ownership is asked from the ledger, not assumed: an address the node does not name as owner signs
    // nothing, and an overview that cannot be read signs nothing either.
    let owner;
    try {
      owner = await chainOwner(api, chainId);
    } catch (error) {
      wipe();
      console.error(`refused: ${error.message}`);
      return 1;
    }
    if (owner !== address) {
      wipe();
      console.error(
        `This phrase is not the owner of AppChain #${chainId}, so nothing was signed and nothing was sent.`,
      );
      return 1;
    }

    const nonce = randomBytes(16).toString("hex");
    const timestamp = Math.floor(Date.now() / 1000);
    const { digest, body } = buildSignedPublishBody(material.publicKey, material.secretKey, {
      chainId,
      gameId,
      published,
      nonce,
      timestamp,
    });
    wipe();

    console.log(`owner           ${address}`);
    console.log(`digest          ${bytesToHex(digest)}`);
    console.log(`action          ${published ? "publish" : "unpublish"} ${gameId} on chain #${chainId}`);

    const response = await fetch(`${api.replace(/\/$/, "")}/api/games/catalog/${gameId}/publish`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });
    const text = await response.text();
    console.log(`POST /api/games/catalog/${gameId}/publish  ${response.status}`);
    console.log(text);
    return response.ok ? 0 : 1;
  }

  if (!owned) {
    console.error("This phrase is not the owner of AppChain #3, so nothing was signed and nothing was sent.");
    material.secretKey.fill(0);
    material.publicKey.fill(0);
    return 1;
  }

  const nonce = randomBytes(16).toString("hex");
  const timestamp = Math.floor(Date.now() / 1000);
  const { digest, body } = buildSignedIdentityBody(material.publicKey, material.secretKey, {
    nonce,
    timestamp,
  });
  material.secretKey.fill(0);
  material.publicKey.fill(0);

  console.log(`digest          ${bytesToHex(digest)}`);
  console.log(`nonce           ${nonce}`);
  console.log(`timestamp       ${timestamp}`);

  const response = await fetch(`${api.replace(/\/$/, "")}/api/games/identities`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  const text = await response.text();
  console.log(`POST /api/games/identities  ${response.status}`);
  console.log(text);
  return response.ok ? 0 : 1;
}

const invokedDirectly =
  process.argv[1] !== undefined && fileURLToPath(import.meta.url) === process.argv[1];
if (invokedDirectly) {
  main(process.argv.slice(2)).then(
    (code) => process.exit(code),
    (error) => {
      console.error(`chess-identity-link: ${error.message}`);
      process.exit(1);
    },
  );
}
