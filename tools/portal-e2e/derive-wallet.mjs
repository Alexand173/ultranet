#!/usr/bin/env node
/**
 * Derive the throwaway owner wallet for the developer-portal rehearsal.
 *
 * It reproduces, byte for byte, what the browser does at `website/src/lib/wallet-crypto.ts`:
 *
 *   seed        = SHA3-256("UltraNet/Dilithium5/keygen/v1" || bip39_seed(phrase))
 *   keypair     = the site's own Dilithium-5 WASM, from that seed
 *   address     = hex(SHA3-256(public_key))
 *
 * The point of doing it outside the browser is *not* to bypass the browser. It is that the AppChain an owner
 * administers has to exist before any page can administer it, and a chain is created by a transaction the owner
 * signs. So the phrase is chosen here, the key is derived here, the chain is registered with this key by
 * `examples/appchain-register-raw.rs`, and then the browser **restores** the same phrase and signs everything
 * else itself. One key, both sides, derived by the same published code.
 *
 * The secret stays on disk, in a file only this user can read, under the system temp directory, and the phrase is
 * never printed. Passwords and the phrase are read by the Playwright script from this file, not from a log.
 *
 *   node tools/portal-e2e/derive-wallet.mjs --out /tmp/portal-e2e/wallet.json
 */
import { readFileSync, writeFileSync, mkdtempSync, chmodSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { tmpdir } from "node:os";

const HERE = dirname(fileURLToPath(import.meta.url));
const REPO = resolve(HERE, "..", "..");
const WEBSITE = join(REPO, "website");
const WASM_PATH = join(WEBSITE, "public", "crypto", "ultra-dilithium5.wasm");

const { generateMnemonic, mnemonicToSeedSync } = await import(
  pathToFileURL(join(WEBSITE, "node_modules", "@scure", "bip39", "index.js")).href
);
const { wordlist } = await import(
  pathToFileURL(join(WEBSITE, "node_modules", "@scure", "bip39", "wordlists", "english.js")).href
);
const { sha3_256 } = await import(
  pathToFileURL(join(WEBSITE, "node_modules", "@noble", "hashes", "sha3.js")).href
);

function flag(name) {
  const index = process.argv.indexOf(name);
  return index === -1 ? undefined : process.argv[index + 1];
}

function hex(bytes) {
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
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

const outPath = flag("--out") ?? join(mkdtempSync(join(tmpdir(), "portal-e2e-")), "wallet.json");
const phrase = generateMnemonic(wordlist, 128);

const domain = new TextEncoder().encode("UltraNet/Dilithium5/keygen/v1");
const bip39Seed = mnemonicToSeedSync(phrase);
const seed = sha3_256(concat(domain, bip39Seed));
bip39Seed.fill(0);

const wasm = await WebAssembly.instantiate(readFileSync(WASM_PATH), {});
const exports = wasm.instance.exports;
const PUBLIC_KEY_BYTES = exports.ultra_public_key_bytes();
const SECRET_KEY_BYTES = exports.ultra_secret_key_bytes();
exports.__stack_pointer.value = 8 * 1024 * 1024;
exports.ultra_reset_heap();

const bytes = new Uint8Array(exports.memory.buffer);
const seedPointer = exports.malloc(32);
bytes.set(seed, seedPointer);
const publicKeyPointer = exports.malloc(PUBLIC_KEY_BYTES);
const secretKeyPointer = exports.malloc(SECRET_KEY_BYTES);
if (exports.ultra_keypair(seedPointer, publicKeyPointer, secretKeyPointer) !== 0) {
  throw new Error("Dilithium-5 key generation failed");
}
const publicKey = Uint8Array.from(bytes.subarray(publicKeyPointer, publicKeyPointer + PUBLIC_KEY_BYTES));
const secretKey = Uint8Array.from(bytes.subarray(secretKeyPointer, secretKeyPointer + SECRET_KEY_BYTES));
const address = hex(sha3_256(publicKey));

// 0600 before anything is written into it: the secret key lands in this file and nowhere else.
writeFileSync(outPath, "", { mode: 0o600 });
chmodSync(outPath, 0o600);
writeFileSync(
  outPath,
  JSON.stringify({ phrase, address, publicKey: hex(publicKey), secretKey: hex(secretKey) }, null, 2),
);

// The address is public and is printed so the node can be funded and the ledger checked. The phrase and the
// secret key are deliberately not: they exist in this file only.
console.log(JSON.stringify({ address, keyFile: outPath }));
