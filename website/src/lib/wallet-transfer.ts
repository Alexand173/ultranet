import {
  WALLET_AES_IV_BYTES,
  WALLET_CRYPTO_VERSION,
  WALLET_KDF_ITERATIONS,
  WALLET_KDF_SALT_BYTES,
  addressFromPublicKey,
  hexToBytes,
  type StoredWallet,
} from "@/lib/wallet-crypto";

/**
 * Moving an encrypted wallet between two origins that the browser treats as separate sites.
 *
 * `https://www.ultranetwork.cc` and `https://ultranetwork.cc` share nothing: a different IndexedDB, a different
 * Local Storage, a different origin. So a wallet created on www cannot be read from the apex by any code, and the
 * only way across is a file the visitor carries themselves. This module is that file's format, and nothing here
 * touches the network.
 *
 * What the file contains: the record that is already on disk — the AES-GCM ciphertext, its salt, its IV, the
 * iteration count, the address and the public key. **Not** the recovery phrase, **not** the seed, **not** the
 * password. The password is only ever asked for where the record is unlocked, so an export needs no password and
 * a person who has forgotten theirs can still move the file (and will still be unable to open it, which is the
 * correct outcome).
 *
 * What the file is: a copy of a key encrypted under a human password. It is worth stealing and worth
 * brute-forcing offline, so the page that offers it says so and the visitor deletes it after importing.
 *
 * Why the address is re-derived here: the file is editable text. `address` and `publicKey` are both in it, and a
 * mismatch means somebody has been at it. `addressFromPublicKey` needs no password and no seed, so this check
 * happens at import, before anything is stored — it is the "does the address match" gate, satisfied without
 * asking for a secret.
 */

export const WALLET_TRANSFER_FORMAT = "ultranet-wallet-transfer";
export const WALLET_TRANSFER_VERSION = 1 as const;

/** The record a browser holds. Mirrors `StoredWallet`; the shape is pinned by the tests below. */
export interface WalletTransfer {
  readonly format: typeof WALLET_TRANSFER_FORMAT;
  readonly version: typeof WALLET_TRANSFER_VERSION;
  /** The origin the export was taken from, so two files can be told apart without opening them. */
  readonly exportedFrom: string;
  /** Unix milliseconds. */
  readonly exportedAt: number;
  readonly wallet: StoredWallet;
}

const ADDRESS_PATTERN = /^[0-9a-f]{64}$/;
const PUBLIC_KEY_PATTERN = /^[0-9a-f]{5184}$/;
/** AES-GCM over a 32-byte seed: 32 bytes of ciphertext plus a 16-byte tag. */
const CIPHERTEXT_BYTES = 48;

export type ImportRefusal = "not-json" | "not-a-transfer" | "unsupported-version" | "malformed-wallet" | "address-mismatch";

export type ParsedTransfer =
  | { ok: true; transfer: WalletTransfer }
  | { ok: false; reason: ImportRefusal };

/** Byte length of a base64 value, or `null` when it is not base64 at all. Decodes nothing, so it stays pure. */
function base64ByteLength(value: unknown): number | null {
  if (typeof value !== "string" || value.length === 0 || value.length % 4 !== 0) return null;
  if (!/^[A-Za-z0-9+/]+={0,2}$/.test(value)) return null;
  const padding = value.endsWith("==") ? 2 : value.endsWith("=") ? 1 : 0;
  return (value.length / 4) * 3 - padding;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isPositiveInteger(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

/**
 * The export, as the text of the file.
 *
 * Every field is written out by name rather than spreading the record: a later addition to `StoredWallet` must not
 * reach a file that leaves the device by accident.
 */
export function exportWalletTransfer(wallet: StoredWallet, exportedFrom: string, exportedAt = Date.now()): string {
  const transfer: WalletTransfer = {
    format: WALLET_TRANSFER_FORMAT,
    version: WALLET_TRANSFER_VERSION,
    exportedFrom,
    exportedAt,
    wallet: {
      version: wallet.version,
      address: wallet.address,
      publicKey: wallet.publicKey,
      encryptedSeed: {
        ciphertext: wallet.encryptedSeed.ciphertext,
        iv: wallet.encryptedSeed.iv,
        salt: wallet.encryptedSeed.salt,
        iterations: wallet.encryptedSeed.iterations,
      },
      createdAt: wallet.createdAt,
      updatedAt: wallet.updatedAt,
    },
  };
  return `${JSON.stringify(transfer, null, 2)}\n`;
}

/** A file name a person can recognise later. Only the first block of the address, which is not a secret. */
export function walletTransferFileName(address: string, exportedAt = Date.now()): string {
  const safe = ADDRESS_PATTERN.test(address) ? address.slice(0, 8) : "unknown";
  const day = new Date(exportedAt).toISOString().slice(0, 10);
  return `ultranet-wallet-${safe}-${day}.json`;
}

/**
 * Read a file the visitor chose, and say exactly what is wrong when it cannot be used.
 *
 * The order matters: a version this build does not know is refused before its fields are inspected, and the
 * address check happens last because it is the only one that costs anything.
 */
export function parseWalletTransfer(raw: string): ParsedTransfer {
  let payload: unknown;
  try {
    payload = JSON.parse(raw);
  } catch {
    return { ok: false, reason: "not-json" };
  }
  if (!isRecord(payload) || payload.format !== WALLET_TRANSFER_FORMAT) {
    return { ok: false, reason: "not-a-transfer" };
  }
  if (payload.version !== WALLET_TRANSFER_VERSION) {
    return { ok: false, reason: "unsupported-version" };
  }
  if (typeof payload.exportedFrom !== "string" || !isPositiveInteger(payload.exportedAt) || !isRecord(payload.wallet)) {
    return { ok: false, reason: "not-a-transfer" };
  }

  const wallet = payload.wallet;
  const encrypted = wallet.encryptedSeed;
  if (!isRecord(encrypted)) return { ok: false, reason: "malformed-wallet" };
  if (wallet.version !== WALLET_CRYPTO_VERSION) return { ok: false, reason: "malformed-wallet" };
  if (typeof wallet.address !== "string" || !ADDRESS_PATTERN.test(wallet.address)) {
    return { ok: false, reason: "malformed-wallet" };
  }
  if (typeof wallet.publicKey !== "string" || !PUBLIC_KEY_PATTERN.test(wallet.publicKey)) {
    return { ok: false, reason: "malformed-wallet" };
  }
  if (!isPositiveInteger(wallet.createdAt) || !isPositiveInteger(wallet.updatedAt)) {
    return { ok: false, reason: "malformed-wallet" };
  }
  if (wallet.updatedAt < wallet.createdAt) return { ok: false, reason: "malformed-wallet" };
  // The record's own encryption parameters: the same ones `decryptWalletSeed` will insist on, checked here so a
  // damaged file is refused at import rather than at the first unlock attempt.
  if (encrypted.iterations !== WALLET_KDF_ITERATIONS) return { ok: false, reason: "malformed-wallet" };
  if (base64ByteLength(encrypted.salt) !== WALLET_KDF_SALT_BYTES) return { ok: false, reason: "malformed-wallet" };
  if (base64ByteLength(encrypted.iv) !== WALLET_AES_IV_BYTES) return { ok: false, reason: "malformed-wallet" };
  if (base64ByteLength(encrypted.ciphertext) !== CIPHERTEXT_BYTES) return { ok: false, reason: "malformed-wallet" };

  // No password, no seed: the address is the hash of the public key, so the pair can be checked as it stands.
  const derived = addressFromPublicKey(hexToBytes(wallet.publicKey));
  if (derived !== wallet.address) return { ok: false, reason: "address-mismatch" };

  return {
    ok: true,
    transfer: {
      format: WALLET_TRANSFER_FORMAT,
      version: WALLET_TRANSFER_VERSION,
      exportedFrom: payload.exportedFrom,
      exportedAt: payload.exportedAt,
      wallet: {
        version: WALLET_CRYPTO_VERSION,
        address: wallet.address,
        publicKey: wallet.publicKey,
        encryptedSeed: {
          ciphertext: encrypted.ciphertext as string,
          iv: encrypted.iv as string,
          salt: encrypted.salt as string,
          iterations: WALLET_KDF_ITERATIONS,
        },
        createdAt: wallet.createdAt,
        updatedAt: wallet.updatedAt,
      },
    },
  };
}

export type ImportDecision =
  /** Nothing is stored here: the record may be written. */
  | { kind: "import"; address: string }
  /** The same key is already stored, so the file adds nothing and nothing is overwritten. */
  | { kind: "already-present"; address: string }
  /** A different wallet is stored here. Importing would replace it, so it is refused. */
  | { kind: "refuse-different"; existing: string; incoming: string };

/**
 * Whether this file may be written over what the browser already holds.
 *
 * The rule is the one the Android store enforces: a wallet is never replaced by an import, because the record
 * being replaced can only be recovered from its own recovery phrase. Importing the same wallet again is not a
 * replacement — it is the same address and the same public key — so it is accepted and reports that it was
 * already there.
 */
export function importDecision(existing: StoredWallet | null, incoming: StoredWallet): ImportDecision {
  if (!existing) return { kind: "import", address: incoming.address };
  if (existing.address === incoming.address && existing.publicKey === incoming.publicKey) {
    return { kind: "already-present", address: incoming.address };
  }
  return { kind: "refuse-different", existing: existing.address, incoming: incoming.address };
}
