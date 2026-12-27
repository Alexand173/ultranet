import { describe, expect, it } from "vitest";
import {
  buildMatchStakeBody,
  buildMatchStakePreimage,
  matchStakeDigest,
  matchStakeDigestHex,
  matchStakePath,
  matchStakeTermsOf,
  resolveStakeDraft,
  signMatchStakeWithProvider,
  stakeEnvelopeBytes,
  stakeEnvelopeHash,
  stakeEnvelopeHex,
  stakeTermsProblem,
  stakeTransferOf,
  MATCH_STAKE_DOMAIN,
  MATCH_STAKE_MAX_LIFETIME_SECONDS,
  MATCH_STAKE_UNITS,
  type StakeTransfer,
} from "@/lib/match-stake";
import {
  ULTRA_WALLET_SIGN_MATCH_STAKE,
  ULTRA_WALLET_SIGN_TRANSACTION,
  type SignedTransaction,
  type UltraWalletProvider,
} from "@/lib/ultra-wallet";
import { bytesToHex, hexToBytes } from "@/lib/wallet-crypto";

const PAYER = "1".repeat(64);
const PAYEE = "2".repeat(64);
const MATCH = "abcdef0123456789";
const NONCE = "abcdef0123456789";
const EXPIRES_AT = 1_800_000_000;

/**
 * The envelope as `src/games/matches.rs` pins it, so the two implementations are compared rather than trusted:
 * `{"sender":"1…","sender_public_key":[17,17,17],…}`, whose SHA3-256 the Rust test asserts separately.
 *
 * Its fee is 10 — ten times the node's floor of `max(1, amount / 100)` for 100 units — on purpose: any fee at or
 * above the floor is legal, and this vector fixes bytes rather than describing a node. The device fakes, which do
 * stand in for the node, use 1.
 */
const PINNED_ENVELOPE =
  '{"sender":"1111111111111111111111111111111111111111111111111111111111111111","sender_public_key":[17,17,17],"recipient":"2222222222222222222222222222222222222222222222222222222222222222","amount":100,"fee":10,"nonce":7,"timestamp":1800000000,"nullifier":[34,34],"gas_limit":100000,"gas_price":1,"signature":[51,51,51,51],"chain_id":0,"version":1}';
const PINNED_ENVELOPE_HASH =
  "aa9a50356d35e58947e230d77468e5cdc1435a57015a270a3e7797cadd80a4ce";
/** And the stake digest over `PINNED_ENVELOPE_HASH` and the terms below, asserted by the Rust test too. */
const PINNED_STAKE_DIGEST =
  "d5d9c6c397ebddf5d28f55ead675a40d5a673225a3da914a36abede9a4597638";

function transfer(): StakeTransfer {
  return {
    sender: PAYER,
    sender_public_key: [17, 17, 17],
    recipient: PAYEE,
    amount: MATCH_STAKE_UNITS,
    fee: 10,
    nonce: 7,
    timestamp: 1_800_000_000,
    nullifier: [34, 34],
    gas_limit: 100_000,
    gas_price: 1,
    signature: [51, 51, 51, 51],
    chain_id: 0,
    version: 1,
  };
}

function draft(nonce = NONCE, expiresAt = EXPIRES_AT) {
  return resolveStakeDraft({ matchId: MATCH, payer: PAYER, payee: PAYEE, nonce, expiresAt });
}

describe("the stake a wallet signs", () => {
  it("hashes the envelope and the terms into the digest the service expects", () => {
    const terms = {
      matchId: MATCH,
      payer: PAYER,
      payee: PAYEE,
      nonce: NONCE,
      expiresAt: EXPIRES_AT,
      // The hash of the pinned envelope, taken from the bytes rather than typed in.
      envelopeHash: stakeEnvelopeHash(transfer()),
    };
    expect(bytesToHex(terms.envelopeHash)).toBe(PINNED_ENVELOPE_HASH);
    expect(matchStakeDigestHex(terms)).toBe(PINNED_STAKE_DIGEST);
  });

  it("lays the preimage out as the server documents it", () => {
    // 23 (domain) + 4+16 (match) + 4+64 (payer) + 4+64 (payee) + 8 (amount) + 4+16 (nonce) + 8 + 32.
    const preimage = buildMatchStakePreimage({
      matchId: MATCH,
      payer: PAYER,
      payee: PAYEE,
      nonce: NONCE,
      expiresAt: EXPIRES_AT,
      envelopeHash: new Uint8Array(32).fill(0x5a),
    });
    expect(preimage).toHaveLength(23 + 20 + 68 + 68 + 8 + 20 + 8 + 32);
    expect(bytesToHex(preimage.slice(0, 23))).toBe(
      bytesToHex(new TextEncoder().encode(MATCH_STAKE_DOMAIN)),
    );
  });

  it("binds the envelope, so a swapped transfer is a different stake", () => {
    const signed = stakeEnvelopeHash(transfer());
    // The same payer, payee and amount — and a fee the payer did not sign.
    const costlier = stakeEnvelopeHash({ ...transfer(), fee: 9_999 });
    const terms = {
      matchId: MATCH,
      payer: PAYER,
      payee: PAYEE,
      nonce: NONCE,
      expiresAt: EXPIRES_AT,
    };
    expect(matchStakeDigestHex({ ...terms, envelopeHash: signed })).not.toBe(
      matchStakeDigestHex({ ...terms, envelopeHash: costlier }),
    );
  });

  it("rejects an envelope hash that is not 32 bytes", () => {
    expect(() =>
      buildMatchStakePreimage({
        matchId: MATCH,
        payer: PAYER,
        payee: PAYEE,
        nonce: NONCE,
        expiresAt: EXPIRES_AT,
        envelopeHash: new Uint8Array(31),
      }),
    ).toThrow(/32-byte envelope hash/);
  });
});

describe("the envelope the service holds", () => {
  it("is the JSON text the server writes for the same transfer", () => {
    const bytes = stakeEnvelopeBytes(transfer());
    expect(new TextDecoder().decode(bytes)).toBe(PINNED_ENVELOPE);
    expect(stakeEnvelopeHex(transfer())).toBe(bytesToHex(bytes));
    expect(bytesToHex(stakeEnvelopeHash(transfer()))).toBe(PINNED_ENVELOPE_HASH);
  });

  it("keeps the wallet's answer in the order serde_json writes it", () => {
    // A wallet answering in another order would hash to something else; the literal must not spread.
    const signed: SignedTransaction = {
      ...transfer(),
      chain_id: 0,
      version: 1,
    };
    expect(Object.keys(stakeTransferOf(signed))).toEqual([
      "sender",
      "sender_public_key",
      "recipient",
      "amount",
      "fee",
      "nonce",
      "timestamp",
      "nullifier",
      "gas_limit",
      "gas_price",
      "signature",
      "chain_id",
      "version",
    ]);
  });
});

describe("the body the route accepts", () => {
  it("carries exactly the keys the service's deny_unknown_fields struct declares", () => {
    const body = buildMatchStakeBody(draft(), transfer(), {
      publicKey: "ab".repeat(32),
      signature: "cd".repeat(32),
    });
    expect(Object.keys(body)).toEqual([
      "payer",
      "payee",
      "amount_units",
      "nonce",
      "expires_at",
      "envelope_hash",
      "envelope",
      "proof",
    ]);
    expect(Object.keys(body.proof)).toEqual(["public_key", "signature"]);
    expect(body.amount_units).toBe(100);
    expect(body.expires_at).toBe(EXPIRES_AT);
    expect(body.envelope_hash).toBe(PINNED_ENVELOPE_HASH);
    expect(new TextDecoder().decode(hexToBytes(body.envelope))).toBe(PINNED_ENVELOPE);
    expect(matchStakePath("530bc94d06453de7d659cf0c5ca53487", MATCH)).toBe(
      `/api/games/matches/530bc94d06453de7d659cf0c5ca53487/${MATCH}/stake`,
    );
  });

  it("signs over the same terms it sends", () => {
    const pinned = draft();
    const transfer0 = transfer();
    const body = buildMatchStakeBody(pinned, transfer0, { publicKey: "ab", signature: "cd" });
    const terms = matchStakeTermsOf(pinned, transfer0);
    // The digest the wallet answers for is reproducible from the body's own fields.
    expect(matchStakeDigestHex(terms)).toBe(PINNED_STAKE_DIGEST);
    expect(bytesToHex(terms.envelopeHash)).toBe(body.envelope_hash);
    expect(terms.nonce).toBe(body.nonce);
    expect(terms.expiresAt).toBe(body.expires_at);
  });
});

describe("the provider path", () => {
  it("signs the transfer, then the digest over that transfer's bytes", async () => {
    const calls: { method: string; params: unknown }[] = [];
    const walletTransfer: SignedTransaction = {
      sender: PAYER,
      sender_public_key: Array.from({ length: 2_592 }, () => 17),
      recipient: PAYEE,
      amount: MATCH_STAKE_UNITS,
      fee: 10,
      nonce: 7,
      timestamp: 1_800_000_000,
      nullifier: Array.from({ length: 32 }, () => 34),
      gas_limit: 100_000,
      gas_price: 1,
      signature: Array.from({ length: 4_627 }, () => 51),
      chain_id: 0,
      version: 1,
    };
    const provider: UltraWalletProvider = {
      async request(request) {
        calls.push({ method: request.method, params: request.params });
        if (request.method === ULTRA_WALLET_SIGN_TRANSACTION) return walletTransfer;
        return { public_key: "ab".repeat(32), signature: "cd".repeat(32) };
      },
    };
    const liveExpiry = Math.floor(Date.now() / 1_000) + 3_600;
    const body = await signMatchStakeWithProvider(
      provider,
      { matchId: MATCH, payer: PAYER, payee: PAYEE, nonce: NONCE, expiresAt: liveExpiry },
      {
        fee: 10,
        nonce: 7,
        timestamp: 1_800_000_000,
        nullifier: new Uint8Array(32).fill(34),
        gasLimit: 100_000,
        gasPrice: 1,
      },
    );

    expect(calls.map((call) => call.method)).toEqual([
      ULTRA_WALLET_SIGN_TRANSACTION,
      ULTRA_WALLET_SIGN_MATCH_STAKE,
    ]);
    const hashed = stakeTransferOf(walletTransfer);
    expect(body.envelope).toBe(stakeEnvelopeHex(hashed));
    expect(body.envelope_hash).toBe(bytesToHex(stakeEnvelopeHash(hashed)));
    // The second signature is over the hash of the bytes the first one returned, not over the terms alone.
    const expected = matchStakeDigest(
      matchStakeTermsOf(draft(NONCE, liveExpiry), hashed),
    );
    expect((calls[1].params as { digest: number[] }).digest).toEqual(Array.from(expected));
    expect(body.proof).toEqual({ public_key: "ab".repeat(32), signature: "cd".repeat(32) });
  });

  it("refuses a wallet answer that is not a transfer this client can read", async () => {
    const provider: UltraWalletProvider = {
      async request() {
        return { sender: PAYER };
      },
    };
    await expect(
      signMatchStakeWithProvider(
        provider,
        {
          matchId: MATCH,
          payer: PAYER,
          payee: PAYEE,
          nonce: NONCE,
          expiresAt: Math.floor(Date.now() / 1_000) + 3_600,
        },
        {
          fee: 10,
          nonce: 7,
          timestamp: 1_800_000_000,
          nullifier: new Uint8Array(32).fill(34),
          gasLimit: 100_000,
          gasPrice: 1,
        },
      ),
    ).rejects.toThrow(/cannot read/);
  });
});

describe("terms worth signing", () => {
  const now = 1_700_000_000;

  it("accepts the arrangement the service accepts", () => {
    expect(
      stakeTermsProblem(
        { matchId: MATCH, payer: PAYER, payee: PAYEE, nonce: NONCE, expiresAt: now + 3_600 },
        now,
      ),
    ).toBeNull();
  });

  it("refuses what the service would refuse, before the wallet is asked", () => {
    const base = { matchId: MATCH, payer: PAYER, payee: PAYEE, nonce: NONCE, expiresAt: now + 3_600 };
    expect(stakeTermsProblem({ ...base, amountUnits: 50 }, now)).toMatch(/exactly 100 base units/);
    expect(stakeTermsProblem({ ...base, payee: PAYER }, now)).toMatch(/against itself/);
    expect(stakeTermsProblem({ ...base, expiresAt: now }, now)).toMatch(/deadline has passed/);
    expect(
      stakeTermsProblem({ ...base, expiresAt: now + MATCH_STAKE_MAX_LIFETIME_SECONDS + 1 }, now),
    ).toMatch(/outlive the next 24 hours/);
    expect(stakeTermsProblem({ ...base, nonce: "xyz" }, now)).toMatch(/nonce is 16 to 64/);
    expect(stakeTermsProblem({ ...base, payee: "2".repeat(63) }, now)).toMatch(/UltraNet addresses/);
  });
});
