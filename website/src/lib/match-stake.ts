import { sha3_256 } from "@noble/hashes/sha3.js";
import { signDilithium5 } from "@/lib/dilithium-wasm";
import { freshNonce } from "@/lib/games-admin";
import {
  type JsonByteArray,
  type SignedTransaction,
  type UltraWalletProvider,
  isSignedTransaction,
  ULTRA_WALLET_SIGN_MATCH_STAKE,
  ULTRA_WALLET_SIGN_TRANSACTION,
  ULTRA_WALLET_TRANSACTION_VERSION,
} from "@/lib/ultra-wallet";
import { bytesToHex, type LocalWalletKeyMaterial } from "@/lib/wallet-crypto";
import { signTransactionLocally } from "@/lib/transaction-signing";

/**
 * A PvP stake: the transfer a player signs *before* the game, so the loser owes nothing afterwards.
 *
 * The service holds no key that may spend a player's money, so a PvP win is not paid out of a pool — it is the
 * loser's own signed transfer, submitted when the match is decided. That makes one thing the whole safety of the
 * design: **the service may only send the transfer the payer signed**, byte for byte. Hence two signatures.
 *
 * ```text
 *   1. the transfer        signed by the wallet, the money: 100 base units to the opponent, its fee, its nonce
 *   2. the binding         signed over SHA3-256 of the transfer's own bytes, plus the terms
 *      digest = SHA3-256(
 *          "UltraNet/match-stake/v1"
 *        || u32le(len) || match_id
 *        || u32le(len) || payer
 *        || u32le(len) || payee
 *        || u64le(amount_units)      exactly PVP_STAKE_UNITS
 *        || u32le(len) || nonce
 *        || u64le(expires_at)        after this the transfer must not be used
 *        || envelope_hash            32 bytes: SHA3-256 of the envelope's bytes
 *      )
 * ```
 *
 * The first signature is the money; the second is the authority to send it, once, for this match. Writing the
 * envelope hash into the digest is what stops a substitution: a service that swapped in a transfer with the same
 * recipient and amount but a larger fee would have nothing whose hash it could reproduce, so it could not send it.
 *
 * Everything here is byte-exact against `src/games/matches.rs` (`stake_digest`) and the field order
 * `serde_json` writes for `SignedTransferRequest`, and both are pinned in `match-stake.test.ts` against values
 * the Rust code asserts. Nothing in this file holds a key: the signer is a callback, and the browser's unlocked
 * wallet — or an extension — is what answers it.
 */

/** The domain separator. Changing it invalidates every stake a client has been taught to build. */
export const MATCH_STAKE_DOMAIN = "UltraNet/match-stake/v1" as const;
/** What a PvP win is worth: the same 100 base units every chess win is worth, in every mode. */
export const MATCH_STAKE_UNITS = 100 as const;
/** The longest a stake may stay claimable, matching `MAX_STAKE_LIFETIME_SECONDS`. */
export const MATCH_STAKE_MAX_LIFETIME_SECONDS = 24 * 3_600;
/** Where a held stake is posted: the match it belongs to, not a game id of its own. */
export function matchStakePath(gameId: string, matchId: string): string {
  return `/api/games/matches/${encodeURIComponent(gameId)}/${encodeURIComponent(matchId)}/stake`;
}

const textEncoder = new TextEncoder();

/** The terms a stake commits to. `envelopeHash` is derived from the transfer, never chosen. */
export interface MatchStakeTerms {
  matchId: string;
  payer: string;
  payee: string;
  nonce: string;
  expiresAt: number;
  envelopeHash: Uint8Array;
  amountUnits?: number;
}

/** What the caller decides: the match, the two wallets, and how long the authority lasts. */
export interface MatchStakeDraft {
  matchId: string;
  payer: string;
  payee: string;
  nonce?: string;
  /** Unix seconds. Defaults to the full 24 hours this client is allowed to ask for. */
  expiresAt?: number;
  amountUnits?: number;
}

/** The transfer's own fields the wallet signs: a plain transfer, with the fee the payer chooses. */
export interface MatchStakeTransferParams {
  fee: number;
  nonce: number;
  timestamp: number;
  nullifier: Uint8Array;
  gasLimit: number;
  gasPrice: number;
}

/**
 * The transfer, with the thirteen fields and the order `serde_json` writes for `SignedTransferRequest`.
 *
 * The order is not cosmetic: the hash of these bytes is what the stake is signed over and what the service
 * stores, so both sides have to produce the same text. Written as a literal rather than spread from the wallet's
 * answer, because a spread would keep whatever order the wallet happened to use.
 */
export interface StakeTransfer {
  sender: string;
  sender_public_key: JsonByteArray;
  recipient: string;
  amount: number;
  fee: number;
  nonce: number;
  timestamp: number;
  nullifier: JsonByteArray;
  gas_limit: number;
  gas_price: number;
  signature: JsonByteArray;
  chain_id: number;
  version: number;
}

/** The body `POST /api/games/matches/{game}/{match}/stake` accepts. */
export interface MatchStakeBody {
  payer: string;
  payee: string;
  amount_units: number;
  nonce: string;
  expires_at: number;
  envelope_hash: string;
  envelope: string;
  proof: { public_key: string; signature: string };
}

export interface MatchStakeProof {
  publicKey: string;
  signature: string;
}

/** A digest goes in, a signature comes out. Tests substitute this; the browser uses the wallet. */
export type MatchStakeSigner = (digest: Uint8Array) => Promise<MatchStakeProof>;

function pushUint32LE(target: number[], value: number): void {
  if (!Number.isSafeInteger(value) || value < 0 || value > 0xffff_ffff) {
    throw new Error("A stake length does not fit in the 32 bits the digest gives it.");
  }
  target.push(value & 0xff, (value >>> 8) & 0xff, (value >>> 16) & 0xff, (value >>> 24) & 0xff);
}

function pushUint64LE(target: number[], value: number): void {
  if (!Number.isSafeInteger(value) || value < 0) {
    throw new Error("A stake integer field must be a non-negative safe integer.");
  }
  let remaining = BigInt(value);
  for (let index = 0; index < 8; index++) {
    target.push(Number(remaining & 0xffn));
    remaining >>= 8n;
  }
}

function pushLengthPrefixed(target: number[], text: string): void {
  const bytes = textEncoder.encode(text);
  pushUint32LE(target, bytes.length);
  for (const byte of bytes) target.push(byte);
}

/** The bytes a stake signs, before hashing. */
export function buildMatchStakePreimage(terms: MatchStakeTerms): Uint8Array {
  if (terms.envelopeHash.length !== 32) {
    throw new Error("A stake commits to a 32-byte envelope hash.");
  }
  const preimage: number[] = [];
  for (const byte of textEncoder.encode(MATCH_STAKE_DOMAIN)) preimage.push(byte);
  pushLengthPrefixed(preimage, terms.matchId);
  pushLengthPrefixed(preimage, terms.payer);
  pushLengthPrefixed(preimage, terms.payee);
  pushUint64LE(preimage, terms.amountUnits ?? MATCH_STAKE_UNITS);
  pushLengthPrefixed(preimage, terms.nonce);
  pushUint64LE(preimage, terms.expiresAt);
  for (const byte of terms.envelopeHash) preimage.push(byte);
  return new Uint8Array(preimage);
}

/** The 32 bytes the wallet signs: SHA3-256 over the preimage, the shape every UltraNet signature has. */
export function matchStakeDigest(terms: MatchStakeTerms): Uint8Array {
  return sha3_256(buildMatchStakePreimage(terms));
}

export function matchStakeDigestHex(terms: MatchStakeTerms): string {
  return bytesToHex(matchStakeDigest(terms));
}

/** The wallet's answer as the shape above, field order included. */
export function stakeTransferOf(signed: SignedTransaction): StakeTransfer {
  return {
    sender: signed.sender,
    sender_public_key: [...signed.sender_public_key],
    recipient: signed.recipient,
    amount: signed.amount,
    fee: signed.fee,
    nonce: signed.nonce,
    timestamp: signed.timestamp,
    nullifier: [...signed.nullifier],
    gas_limit: signed.gas_limit,
    gas_price: signed.gas_price,
    signature: [...signed.signature],
    chain_id: signed.chain_id,
    version: signed.version,
  };
}

/** The exact bytes the service will store and later submit: the JSON text of the transfer. */
export function stakeEnvelopeBytes(transfer: StakeTransfer): Uint8Array {
  return textEncoder.encode(JSON.stringify(transfer));
}

export function stakeEnvelopeHex(transfer: StakeTransfer): string {
  return bytesToHex(stakeEnvelopeBytes(transfer));
}

/** What the stake binds: the hash the service checks the stored envelope against before sending it. */
export function stakeEnvelopeHash(transfer: StakeTransfer): Uint8Array {
  return sha3_256(stakeEnvelopeBytes(transfer));
}

/** What a draft fixes once and for all: a nonce and a deadline are chosen here, never per call. */
export interface ResolvedMatchStakeDraft {
  matchId: string;
  payer: string;
  payee: string;
  nonce: string;
  expiresAt: number;
  amountUnits: number;
}

/**
 * Pin the draft's chosen fields exactly once.
 *
 * The nonce and the deadline are part of the digest, so a second call that generated a fresh nonce would sign a
 * different binding than the body it accompanies. Every flow therefore resolves the draft first and passes the
 * result on, rather than reading defaults twice.
 */
export function resolveStakeDraft(
  draft: MatchStakeDraft,
  now = Math.floor(Date.now() / 1_000),
): ResolvedMatchStakeDraft {
  return {
    matchId: draft.matchId,
    payer: draft.payer,
    payee: draft.payee,
    nonce: draft.nonce ?? freshNonce(),
    expiresAt: draft.expiresAt ?? now + MATCH_STAKE_MAX_LIFETIME_SECONDS,
    amountUnits: draft.amountUnits ?? MATCH_STAKE_UNITS,
  };
}

/** The terms, with the envelope hash taken from the transfer rather than from the caller. */
export function matchStakeTermsOf(
  draft: ResolvedMatchStakeDraft,
  transfer: StakeTransfer,
): MatchStakeTerms {
  return {
    matchId: draft.matchId,
    payer: draft.payer,
    payee: draft.payee,
    nonce: draft.nonce,
    expiresAt: draft.expiresAt,
    amountUnits: draft.amountUnits,
    envelopeHash: stakeEnvelopeHash(transfer),
  };
}

/** The body the route accepts, assembled from the transfer and the proof over its hash. */
export function buildMatchStakeBody(
  draft: ResolvedMatchStakeDraft,
  transfer: StakeTransfer,
  proof: MatchStakeProof,
): MatchStakeBody {
  const terms = matchStakeTermsOf(draft, transfer);
  return {
    payer: terms.payer,
    payee: terms.payee,
    amount_units: terms.amountUnits ?? MATCH_STAKE_UNITS,
    nonce: terms.nonce,
    expires_at: terms.expiresAt,
    envelope_hash: bytesToHex(terms.envelopeHash),
    envelope: stakeEnvelopeHex(transfer),
    proof: { public_key: proof.publicKey, signature: proof.signature },
  };
}

/**
 * What is wrong with these terms, if anything, before a wallet is asked to sign them.
 *
 * The same four rules the service applies without the signature (`check_stake`), restated so a player is told
 * which one they hit instead of receiving a `stake_refused` from the wire. Returning `null` means "worth signing",
 * not "accepted": the signature and the match are the service's to judge.
 */
export function stakeTermsProblem(
  draft: MatchStakeDraft,
  now = Math.floor(Date.now() / 1_000),
): string | null {
  const amount = draft.amountUnits ?? MATCH_STAKE_UNITS;
  if (amount !== MATCH_STAKE_UNITS) {
    return `A PvP stake is exactly ${MATCH_STAKE_UNITS} base units.`;
  }
  if (!/^[0-9a-f]{64}$/.test(draft.payer) || !/^[0-9a-f]{64}$/.test(draft.payee)) {
    return "Both sides of a stake have to be UltraNet addresses.";
  }
  if (draft.payer === draft.payee) return "A wallet cannot stake against itself.";
  const nonce = draft.nonce;
  if (nonce !== undefined && !/^[0-9a-f]{16,64}$/.test(nonce)) {
    return "A stake nonce is 16 to 64 lowercase hexadecimal characters.";
  }
  const expiresAt = draft.expiresAt;
  if (expiresAt !== undefined) {
    if (!Number.isInteger(expiresAt)) return "The stake's deadline has to be a whole number of seconds.";
    if (expiresAt <= now) return "That deadline has passed, so the transfer could never be used.";
    if (expiresAt > now + MATCH_STAKE_MAX_LIFETIME_SECONDS) {
      return "A stake may not outlive the next 24 hours.";
    }
  }
  return null;
}

/** A proof is hex and only hex; a wallet answering in the transaction shape would otherwise fail server-side. */
function isStakeProof(value: unknown): value is { public_key: string; signature: string } {
  if (!value || typeof value !== "object") return false;
  const proof = value as { public_key?: unknown; signature?: unknown };
  return (
    typeof proof.public_key === "string" &&
    /^[0-9a-f]+$/.test(proof.public_key) &&
    typeof proof.signature === "string" &&
    /^[0-9a-f]+$/.test(proof.signature)
  );
}

/** The wallet's `ultranet_signMatchStake` as a signer this module can use. */
export function providerStakeSigner(provider: UltraWalletProvider): MatchStakeSigner {
  return async (digest) => {
    const signed = await provider.request({
      method: ULTRA_WALLET_SIGN_MATCH_STAKE,
      params: { digest: Array.from(digest) },
    });
    if (!isStakeProof(signed)) {
      throw new Error("The wallet returned a stake proof this client cannot read.");
    }
    return { publicKey: signed.public_key, signature: signed.signature };
  };
}

/**
 * The browser-held key answering `ultranet_signMatchStake`, for a page that keeps its own wallet unlocked.
 *
 * `signDilithium5` is called directly rather than through a one-shot helper: the same unlocked wallet signs the
 * transfer and then the binding, and wiping the key pair after the first would leave the second unsigned.
 */
export function createLocalMatchStakeProvider(
  getMaterial: () => LocalWalletKeyMaterial | null,
): UltraWalletProvider {
  return {
    async request(request) {
      if (request.method !== ULTRA_WALLET_SIGN_MATCH_STAKE) {
        throw new Error("This local wallet only signs match-stake digests.");
      }
      const material = getMaterial();
      if (!material) throw new Error("The local wallet is locked. Unlock it before staking a match.");
      const digest = new Uint8Array(request.params.digest);
      if (digest.length !== 32) throw new Error("A stake proof signs a 32-byte digest.");
      const secretKey = new Uint8Array(material.secretKey);
      try {
        const signature = await signDilithium5(digest, secretKey);
        return {
          public_key: bytesToHex(new Uint8Array(material.publicKey)),
          signature: bytesToHex(signature),
        };
      } finally {
        digest.fill(0);
        secretKey.fill(0);
      }
    },
  };
}

/**
 * The whole stake with the page's own key: the transfer first, then the binding over its bytes.
 *
 * Two signatures over two different things, made by one wallet — which is why the transfer is built here rather
 * than handed in: the hash has to be taken from the bytes that will actually be submitted.
 */
export async function signMatchStakeLocally(
  material: LocalWalletKeyMaterial,
  draft: MatchStakeDraft,
  params: MatchStakeTransferParams,
): Promise<MatchStakeBody> {
  const resolved = resolveStakeDraft(draft);
  const problem = stakeTermsProblem(resolved);
  if (problem) throw new Error(problem);
  const signed = await signTransactionLocally(material, {
    recipient: resolved.payee,
    amount: resolved.amountUnits,
    fee: params.fee,
    nonce: params.nonce,
    timestamp: params.timestamp,
    nullifier: Array.from(params.nullifier),
    gasLimit: params.gasLimit,
    gasPrice: params.gasPrice,
  });
  const transfer = stakeTransferOf(signed);
  const terms = matchStakeTermsOf(resolved, transfer);
  const digest = matchStakeDigest(terms);
  const secretKey = new Uint8Array(material.secretKey);
  try {
    const signature = await signDilithium5(digest, secretKey);
    return buildMatchStakeBody(resolved, transfer, {
      publicKey: bytesToHex(new Uint8Array(material.publicKey)),
      signature: bytesToHex(signature),
    });
  } finally {
    digest.fill(0);
    secretKey.fill(0);
  }
}

/**
 * The whole stake through an extension wallet: it signs the transfer, this module hashes those bytes, and it
 * signs the binding over that hash. Two prompts, because they authorise two different things.
 */
export async function signMatchStakeWithProvider(
  provider: UltraWalletProvider,
  draft: MatchStakeDraft,
  params: MatchStakeTransferParams,
): Promise<MatchStakeBody> {
  const resolved = resolveStakeDraft(draft);
  const problem = stakeTermsProblem(resolved);
  if (problem) throw new Error(problem);
  const signed = await provider.request({
    method: ULTRA_WALLET_SIGN_TRANSACTION,
    params: {
      recipient: resolved.payee,
      amount: resolved.amountUnits,
      fee: params.fee,
      nonce: params.nonce,
      timestamp: params.timestamp,
      nullifier: Array.from(params.nullifier),
      gasLimit: params.gasLimit,
      gasPrice: params.gasPrice,
      chainId: 0,
      version: ULTRA_WALLET_TRANSACTION_VERSION,
    },
  });
  if (!isSignedTransaction(signed)) {
    throw new Error("The wallet returned a transfer this client cannot read.");
  }
  const transfer = stakeTransferOf(signed);
  const terms = matchStakeTermsOf(resolved, transfer);
  const digest = matchStakeDigest(terms);
  try {
    const proof = await providerStakeSigner(provider)(digest);
    return buildMatchStakeBody(resolved, transfer, proof);
  } finally {
    digest.fill(0);
  }
}
