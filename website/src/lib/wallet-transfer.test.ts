import { describe, expect, it } from "vitest";
import {
  WALLET_KDF_ITERATIONS,
  addressFromPublicKey,
  bytesToHex,
  type StoredWallet,
} from "@/lib/wallet-crypto";
import {
  WALLET_TRANSFER_FORMAT,
  WALLET_TRANSFER_VERSION,
  exportWalletTransfer,
  importDecision,
  parseWalletTransfer,
  walletTransferFileName,
} from "@/lib/wallet-transfer";

/**
 * The transfer file, tested without a browser.
 *
 * The fixture builds a real address from a real public key (`addressFromPublicKey` is a SHA3 hash, not a key
 * generation), so the address check in `parseWalletTransfer` is exercised for real. The encrypted seed is base64
 * of the exact byte lengths the record allows — 16 salt, 12 IV, 48 ciphertext — because those lengths are what the
 * import refuses a damaged file on.
 */
function walletFixture(overrides: Partial<StoredWallet> = {}): StoredWallet {
  const publicKeyBytes = new Uint8Array(2_592).map((_, index) => (index * 7) % 256);
  return {
    version: 1,
    address: addressFromPublicKey(publicKeyBytes),
    publicKey: bytesToHex(publicKeyBytes),
    encryptedSeed: {
      salt: `${"A".repeat(22)}==`,
      iv: "B".repeat(16),
      ciphertext: "C".repeat(64),
      iterations: WALLET_KDF_ITERATIONS,
    },
    createdAt: 1_797_000_000_000,
    updatedAt: 1_797_000_500_000,
    ...overrides,
  };
}

function fileOf(wallet: StoredWallet, exportedAt = 1_797_000_600_000): string {
  return exportWalletTransfer(wallet, "https://www.ultranetwork.cc", exportedAt);
}

describe("exporting a wallet to a file", () => {
  it("writes the encrypted record and nothing that could open it", () => {
    const wallet = walletFixture();
    const parsed = JSON.parse(fileOf(wallet));

    expect(parsed.format).toBe(WALLET_TRANSFER_FORMAT);
    expect(parsed.version).toBe(WALLET_TRANSFER_VERSION);
    expect(parsed.exportedFrom).toBe("https://www.ultranetwork.cc");
    // The shape is pinned: a field added to `StoredWallet` later must not travel by accident.
    expect(Object.keys(parsed.wallet).sort()).toEqual(
      ["address", "createdAt", "encryptedSeed", "publicKey", "updatedAt", "version"].sort(),
    );
    expect(Object.keys(parsed.wallet.encryptedSeed).sort()).toEqual(
      ["ciphertext", "iterations", "iv", "salt"].sort(),
    );
    // No plaintext secret of any kind: the only key material in the file is the ciphertext. `encryptedSeed` is
    // the record's field name, so the match is on the keys that would hold a secret, not on the substring.
    const text = fileOf(wallet);
    expect(text).not.toMatch(/"seed"\s*:/i);
    expect(text).not.toMatch(/"recovery[_ ]?phrase"\s*:/i);
    expect(text).not.toMatch(/"password"\s*:/i);
    expect(text).not.toMatch(/"private[_ ]?key"\s*:/i);
    expect(parsed.wallet).not.toHaveProperty("seed");
  });

  it("round-trips through the parser unchanged", () => {
    const wallet = walletFixture();
    const result = parseWalletTransfer(fileOf(wallet));

    expect(result.ok).toBe(true);
    if (!result.ok) throw new Error("expected the file to parse");
    expect(result.transfer.wallet).toEqual(wallet);
  });

  it("names the file after the address, not the person", () => {
    const wallet = walletFixture();
    expect(walletTransferFileName(wallet.address, 1_797_000_600_000)).toBe(
      `ultranet-wallet-${wallet.address.slice(0, 8)}-2026-12-11.json`,
    );
    // A malformed address is not written into a file name; the date is passed, never read from the clock here.
    expect(walletTransferFileName("not-an-address", 1_797_000_600_000)).toBe(
      "ultranet-wallet-unknown-2026-12-11.json",
    );
  });
});

describe("refusing a file that is not the wallet it claims to be", () => {
  it("refuses text that is not JSON, and JSON that is not a transfer", () => {
    expect(parseWalletTransfer("not json")).toEqual({ ok: false, reason: "not-json" });
    expect(parseWalletTransfer("{}")).toEqual({ ok: false, reason: "not-a-transfer" });
    expect(parseWalletTransfer(JSON.stringify({ format: WALLET_TRANSFER_FORMAT }))).toEqual({
      ok: false,
      reason: "unsupported-version",
    });
  });

  it("refuses a version it does not know before it reads the record", () => {
    const transfer = JSON.parse(fileOf(walletFixture()));
    transfer.version = 2;
    expect(parseWalletTransfer(JSON.stringify(transfer))).toEqual({ ok: false, reason: "unsupported-version" });
  });

  it("refuses a public key that does not hash to the address in the file", () => {
    // The one check that makes an edited file useless without asking for a password.
    const transfer = JSON.parse(fileOf(walletFixture()));
    const otherKey = new Uint8Array(2_592).map((_, index) => (index * 11 + 3) % 256);
    transfer.wallet.publicKey = bytesToHex(otherKey);
    expect(parseWalletTransfer(JSON.stringify(transfer))).toEqual({ ok: false, reason: "address-mismatch" });
  });

  it("refuses encryption metadata of the wrong size or iteration count", () => {
    interface TransferFileShape {
      format: string;
      version: number;
      exportedFrom: string;
      exportedAt: number;
      wallet: {
        address: string;
        publicKey: string;
        createdAt: number;
        updatedAt: number;
        encryptedSeed: { salt: string; iv: string; ciphertext: string; iterations: number };
      };
    }
    const damages: Array<[string, (file: TransferFileShape) => void]> = [
      ["short salt", (file) => (file.wallet.encryptedSeed.salt = "AAAA")],
      ["long iv", (file) => (file.wallet.encryptedSeed.iv = "A".repeat(24))],
      ["short ciphertext", (file) => (file.wallet.encryptedSeed.ciphertext = "C".repeat(60))],
      ["foreign iteration count", (file) => (file.wallet.encryptedSeed.iterations = 1_000)],
      ["salt that is not base64", (file) => (file.wallet.encryptedSeed.salt = "not base64!!")],
      ["address that is not an address", (file) => (file.wallet.address = "xyz")],
      ["record dated before it was created", (file) => (file.wallet.updatedAt = file.wallet.createdAt - 1)],
    ];
    for (const [label, damage] of damages) {
      const transfer = JSON.parse(fileOf(walletFixture())) as TransferFileShape;
      damage(transfer);
      expect(parseWalletTransfer(JSON.stringify(transfer)), label).toEqual({
        ok: false,
        reason: "malformed-wallet",
      });
    }
  });
});

describe("importing over what this browser already holds", () => {
  it("writes when nothing is stored", () => {
    const incoming = walletFixture();
    expect(importDecision(null, incoming)).toEqual({ kind: "import", address: incoming.address });
  });

  it("reports the same wallet as already present instead of rewriting it", () => {
    const wallet = walletFixture();
    expect(importDecision(wallet, walletFixture())).toEqual({ kind: "already-present", address: wallet.address });
  });

  it("refuses to replace a different wallet, and names both addresses", () => {
    const existing = walletFixture();
    const incoming = walletFixture({
      address: addressFromPublicKey(new Uint8Array(2_592).map((_, index) => (index * 13 + 1) % 256)),
      publicKey: bytesToHex(new Uint8Array(2_592).map((_, index) => (index * 13 + 1) % 256)),
    });
    expect(importDecision(existing, incoming)).toEqual({
      kind: "refuse-different",
      existing: existing.address,
      incoming: incoming.address,
    });
  });
});
