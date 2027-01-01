import type { AuthLoginPayload } from "@/lib/auth-payload";

export const ULTRA_WALLET_SIGN_VALIDATOR_PROPOSAL =
  "ultranet_signValidatorProposal" as const;
export const ULTRA_WALLET_SIGN_AUTHENTICATION_CHALLENGE =
  "ultranet_signAuthenticationChallenge" as const;
export const ULTRA_WALLET_SIGN_TRANSACTION = "ultranet_signTransaction" as const;
/**
 * Signs one 32-byte game-administration digest (`src/lib/games-admin.ts`), for a game's owner.
 *
 * The payload is the digest and nothing else: the wallet never sees the request, so a page cannot talk a key
 * into signing a value the caller did not decide, and the returned proof carries only a public key and a
 * signature — there is no field in which a secret key could travel.
 */
export const ULTRA_WALLET_SIGN_GAME_ADMIN = "ultranet_signGameAdmin" as const;
/**
 * Signs one 32-byte match-stake digest (`src/lib/match-stake.ts`).
 *
 * It is a separate method from `ultranet_signTransaction` because it authorises something different: not a
 * transfer the page is making now, but the transfer the service may submit later, if this side loses. The digest
 * commits to the whole envelope including its fee, so the service cannot send a costlier transfer than the one
 * the wallet signed — and the payload is the digest alone, so a page cannot re-word what is being authorised.
 */
export const ULTRA_WALLET_SIGN_MATCH_STAKE = "ultranet_signMatchStake" as const;
/**
 * Signs one 32-byte player-action digest: a match declaration, its acceptance, its start, a ply, or its result.
 *
 * The same shape as the two above it, and for the same reason: the payload is the digest and nothing else, so a
 * page cannot re-word what a key is asked to authorise, and the answer carries no secret. A separate method from
 * `ultranet_signGameAdmin` because it authorises a *player* action, not a game owner's catalogue change — one key
 * may be both, and the desktop wallet should be able to tell the two prompts apart.
 */
export const ULTRA_WALLET_SIGN_GAME_EVENT = "ultranet_signGameEvent" as const;
export const ULTRA_WALLET_SIGNING_ENVELOPE_VERSION = 2 as const;
export const ULTRA_WALLET_TRANSACTION_VERSION = 1 as const;
export const ULTRA_WALLET_AUTH_VERSION = 1 as const;
export const ULTRA_WALLET_PUBLIC_KEY_BYTES = 2_592 as const;
export const ULTRA_WALLET_SIGNATURE_BYTES = 4_627 as const;

export type JsonByteArray = number[];

export interface SignValidatorProposalParams {
  metadata: string;
  proposalPublicKey: string;
  version: typeof ULTRA_WALLET_SIGNING_ENVELOPE_VERSION;
}

export interface UltraWalletSignValidatorProposalRequest {
  method: typeof ULTRA_WALLET_SIGN_VALIDATOR_PROPOSAL;
  params: SignValidatorProposalParams;
}

export interface SignAuthenticationChallengeParams {
  challengeId: string;
  challenge: string;
  nodeIdentifier: string;
  expiresAt: number;
  version: typeof ULTRA_WALLET_AUTH_VERSION;
}

export interface UltraWalletSignAuthenticationChallengeRequest {
  method: typeof ULTRA_WALLET_SIGN_AUTHENTICATION_CHALLENGE;
  params: SignAuthenticationChallengeParams;
}

export interface SignTransactionParams {
  recipient: string;
  amount: number;
  fee: number;
  nonce: number;
  timestamp: number;
  nullifier: JsonByteArray;
  gasLimit: number;
  gasPrice: number;
  chainId: 0;
  version: typeof ULTRA_WALLET_TRANSACTION_VERSION;
}

export interface UltraWalletSignTransactionRequest {
  method: typeof ULTRA_WALLET_SIGN_TRANSACTION;
  params: SignTransactionParams;
}

export interface SignGameAdminParams {
  /** The 32 bytes `games-admin.ts` built. Bytes rather than a string, so no encoding can drift in transit. */
  digest: JsonByteArray;
}

export interface UltraWalletSignGameAdminRequest {
  method: typeof ULTRA_WALLET_SIGN_GAME_ADMIN;
  params: SignGameAdminParams;
}

export interface SignMatchStakeParams {
  /** The 32 bytes the stake commits to. Bytes, not hex, for the same reason a game-administration proof is. */
  digest: JsonByteArray;
}

export interface UltraWalletSignMatchStakeRequest {
  method: typeof ULTRA_WALLET_SIGN_MATCH_STAKE;
  params: SignMatchStakeParams;
}

export interface SignGameEventParams {
  /** The 32 bytes `match-signing.ts` built for one player action. Bytes, not hex, so no encoding can drift. */
  digest: JsonByteArray;
}

export interface UltraWalletSignGameEventRequest {
  method: typeof ULTRA_WALLET_SIGN_GAME_EVENT;
  params: SignGameEventParams;
}

/** What a game-administration signature is: a public key and a signature over one digest. Never a secret. */
export interface GameAdminSignature {
  public_key: string;
  signature: string;
}

export interface SignedAuthenticationChallenge {
  public_key: JsonByteArray;
  signature: JsonByteArray;
}

export interface AuthChallenge {
  challengeId: string;
  challenge: string;
  nodeIdentifier: string;
  expiresAt: number;
  version: typeof ULTRA_WALLET_AUTH_VERSION;
}

export interface AuthSessionPayload {
  node_identifier: string;
  expires_at: number;
}

export interface SignedValidatorProposal {
  sender: string;
  sender_public_key: JsonByteArray;
  proposal_public_key: JsonByteArray;
  nonce: number;
  timestamp: number;
  nullifier: JsonByteArray;
  signature: JsonByteArray;
  version: typeof ULTRA_WALLET_SIGNING_ENVELOPE_VERSION;
}

export interface ValidatorProposalRequest extends SignedValidatorProposal {
  metadata: string;
}

export interface SignedTransaction {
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
  chain_id: 0;
  version: typeof ULTRA_WALLET_TRANSACTION_VERSION;
}

export interface UltraWalletProvider {
  request(
    request:
      | UltraWalletSignValidatorProposalRequest
      | UltraWalletSignAuthenticationChallengeRequest
      | UltraWalletSignTransactionRequest
      | UltraWalletSignGameAdminRequest
      | UltraWalletSignMatchStakeRequest
      | UltraWalletSignGameEventRequest,
  ): Promise<unknown>;
}

export interface UltraWalletError {
  code?: string | number;
  message: string;
  data?: unknown;
}

function isJsonByteArray(value: unknown): value is JsonByteArray {
  return (
    Array.isArray(value) &&
    value.length > 0 &&
    value.every(
      (byte) =>
        typeof byte === "number" &&
        Number.isInteger(byte) &&
        byte >= 0 &&
        byte <= 255,
    )
  );
}

function isSafeUint(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

function isUltraAddress(value: unknown): value is string {
  return typeof value === "string" && /^[0-9a-f]{64}$/.test(value);
}

export function isSignedValidatorProposal(
  value: unknown,
): value is SignedValidatorProposal {
  if (!value || typeof value !== "object") return false;

  const proposal = value as Partial<SignedValidatorProposal>;
  return (
    isUltraAddress(proposal.sender) &&
    isJsonByteArray(proposal.sender_public_key) &&
    proposal.sender_public_key.length === ULTRA_WALLET_PUBLIC_KEY_BYTES &&
    isJsonByteArray(proposal.proposal_public_key) &&
    proposal.proposal_public_key.length === ULTRA_WALLET_PUBLIC_KEY_BYTES &&
    isSafeUint(proposal.nonce) &&
    isSafeUint(proposal.timestamp) &&
    isJsonByteArray(proposal.nullifier) &&
    proposal.nullifier.length === 32 &&
    isJsonByteArray(proposal.signature) &&
    proposal.signature.length === ULTRA_WALLET_SIGNATURE_BYTES &&
    proposal.version === ULTRA_WALLET_SIGNING_ENVELOPE_VERSION
  );
}

/**
 * A game-administration proof is hex, and only hex. A shape guard rather than a cast, because a wallet that
 * answered with a JSON byte array (the transaction shape) would otherwise produce a body the service rejects as
 * `proof_invalid` after the user had already signed.
 */
export function isGameAdminSignature(value: unknown): value is GameAdminSignature {
  if (!value || typeof value !== "object") return false;
  const proof = value as Partial<GameAdminSignature>;
  return (
    typeof proof.public_key === "string" &&
    /^[0-9a-f]+$/.test(proof.public_key) &&
    typeof proof.signature === "string" &&
    /^[0-9a-f]+$/.test(proof.signature)
  );
}

export function isSignedAuthenticationChallenge(
  value: unknown,
): value is SignedAuthenticationChallenge {
  if (!value || typeof value !== "object") return false;
  const signed = value as Partial<SignedAuthenticationChallenge>;
  return isJsonByteArray(signed.public_key) && isJsonByteArray(signed.signature);
}

export function isSignedTransaction(value: unknown): value is SignedTransaction {
  if (!value || typeof value !== "object") return false;

  const transaction = value as Partial<SignedTransaction>;
  return (
    isUltraAddress(transaction.sender) &&
    isJsonByteArray(transaction.sender_public_key) &&
    transaction.sender_public_key.length === ULTRA_WALLET_PUBLIC_KEY_BYTES &&
    isUltraAddress(transaction.recipient) &&
    isSafeUint(transaction.amount) &&
    isSafeUint(transaction.fee) &&
    isSafeUint(transaction.nonce) &&
    isSafeUint(transaction.timestamp) &&
    isJsonByteArray(transaction.nullifier) &&
    transaction.nullifier.length === 32 &&
    isSafeUint(transaction.gas_limit) &&
    isSafeUint(transaction.gas_price) &&
    isJsonByteArray(transaction.signature) &&
    transaction.signature.length === ULTRA_WALLET_SIGNATURE_BYTES &&
    transaction.chain_id === 0 &&
    transaction.version === ULTRA_WALLET_TRANSACTION_VERSION
  );
}

export function buildAuthenticationLoginRequest(
  challenge: AuthChallenge,
  signed: SignedAuthenticationChallenge,
): AuthLoginPayload {
  return {
    challenge_id: challenge.challengeId,
    challenge: challenge.challenge,
    node_identifier: challenge.nodeIdentifier,
    expires_at: challenge.expiresAt,
    version: challenge.version,
    public_key: signed.public_key,
    signature: signed.signature,
  };
}

export function buildValidatorProposalRequest(
  signedProposal: SignedValidatorProposal,
  metadata: string,
): ValidatorProposalRequest {
  return {
    sender: signedProposal.sender,
    sender_public_key: [...signedProposal.sender_public_key],
    proposal_public_key: [...signedProposal.proposal_public_key],
    nonce: signedProposal.nonce,
    timestamp: signedProposal.timestamp,
    nullifier: [...signedProposal.nullifier],
    signature: [...signedProposal.signature],
    version: signedProposal.version,
    metadata: metadata.trim(),
  };
}

export function buildTransactionRequest(
  signedTransaction: SignedTransaction,
): SignedTransaction {
  return {
    ...signedTransaction,
    sender: signedTransaction.sender.trim(),
    recipient: signedTransaction.recipient.trim(),
    sender_public_key: [...signedTransaction.sender_public_key],
    nullifier: [...signedTransaction.nullifier],
    signature: [...signedTransaction.signature],
  };
}

export function getUltraWalletProvider(): UltraWalletProvider | undefined {
  if (typeof window === "undefined") return undefined;
  return window.ultraWallet;
}
