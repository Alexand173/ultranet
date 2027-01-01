import { sha3_256 } from "@noble/hashes/sha3.js";
import { signDilithium5 } from "@/lib/dilithium-wasm";
import {
  ULTRA_WALLET_SIGN_GAME_EVENT,
  type JsonByteArray,
  type UltraWalletProvider,
} from "@/lib/ultra-wallet";
import { bytesToHex, type LocalWalletKeyMaterial } from "@/lib/wallet-crypto";

/**
 * The bytes a player signs to declare, accept, start, move in, or end a match.
 *
 * PvP has no session and no bearer token: every write on this surface is authenticated by one Dilithium signature
 * over one SHA3-256 digest, and the service derives the wallet from the public key rather than trusting a claimed
 * address. That makes the *bytes* the contract — a field in the wrong order, a missing length prefix, or a chain id
 * written as eight bytes instead of four produces a signature the service refuses with "the event proof did not
 * verify", which says nothing about which byte was wrong.
 *
 * So each layout below is written once, in the order `src/games/{matches,transcript,event}.rs` writes it, and pinned
 * by a test against the same values the Rust code asserts. Every string is `u32le(len) || utf8`, every integer is
 * little-endian, and the domain separates one action from another so a signature for a ply can never be replayed as
 * a declaration.
 *
 * Nothing here holds a key: the signer is a callback, and the browser's unlocked wallet answers it with a digest in
 * and a proof out.
 */

/** `match_preimage`, `matches.rs`. A declaration that names no ruleset, which is Classic by definition. */
export const GAME_MATCH_DOMAIN = "UltraNet/game-match/v1" as const;
/**
 * The same declaration with the ruleset named, `matches.rs`.
 *
 * A second domain rather than a flag in the first: the shorter message has no room for a field, so every signature a
 * client has already been taught to build still verifies and still means Classic, and a v1 signature can never be read
 * as agreeing to a ruleset it does not name.
 */
export const GAME_MATCH_DOMAIN_V2 = "UltraNet/game-match/v2" as const;
/** `start_preimage`, `matches.rs`. */
export const GAME_START_DOMAIN = "UltraNet/game-start/v1" as const;
/** `move_preimage`, `transcript.rs`. */
export const GAME_MOVE_DOMAIN = "UltraNet/game-move/v1" as const;
/** `event_preimage`, `event.rs`. */
export const GAME_EVENT_DOMAIN = "UltraNet/game-event/v1" as const;
/** `state_commitment`, `event.rs`. */
export const GAME_STATE_DOMAIN = "UltraNet/game-state/v1" as const;

/** How far a signature's timestamp may sit from the service's clock, in seconds (`PROOF_WINDOW_SECONDS`). */
export const PROOF_WINDOW_SECONDS = 300 as const;

/** The most plies a transcript may hold, matching `MAX_MOVE_PLIES`. */
export const MAX_MATCH_PLIES = 512 as const;

/** The three things that end a match. `draw_agreed` is the only one that carries no side. */
export type MatchEventKind = "result" | "resign" | "draw_agreed";

/** The player a side byte names: 0 is White, 1 is Black, exactly as the payload's `playerSide` is encoded. */
export type MatchSide = 0 | 1;

/**
 * The rulesets a networked match may be played under.
 *
 * Random is absent on purpose: a Random game is played from a position the service issues to one wallet for one day,
 * and a match carries no start — combining them would need a field the declaration does not have.
 */
export type MatchMode = "classic" | "anti";

export interface MatchDeclarationTerms {
  readonly gameId: string;
  readonly chainId: number;
  readonly matchId: string;
  readonly white: string;
  readonly black: string;
  /** The ruleset, when the declaration names one. Absent is the `v1` message, which is Classic. */
  readonly mode?: MatchMode;
  readonly nonce: string;
  readonly timestamp: number;
}

export interface MatchStartTerms {
  readonly gameId: string;
  readonly chainId: number;
  readonly matchId: string;
  readonly nonce: string;
  readonly timestamp: number;
}

export interface MatchMoveTerms {
  readonly gameId: string;
  readonly chainId: number;
  readonly matchId: string;
  readonly ply: number;
  /** UCI: `e2e4`, or `e7e8q` for a promotion. */
  readonly move: string;
  readonly nonce: string;
  readonly timestamp: number;
}

export interface MatchEventTerms {
  readonly kind: MatchEventKind;
  readonly gameId: string;
  readonly chainId: number;
  readonly matchId: string;
  /**
   * The commitment to the position, 32 bytes: `stateCommitment()` over the `result/v1` payload.
   *
   * The payload itself is not carried here — the event signs the commitment, and the commitment is what the service
   * recomputes from the payload it receives. Taking the digest rather than the bytes keeps one implementation of
   * "what a position commits to" and lets a test pin an event against bytes it did not build.
   */
  readonly commitment: Uint8Array;
  readonly white: string;
  readonly black: string;
  /** Which player is signing. Omitted from the preimage for an agreed draw, which both players sign. */
  readonly side: MatchSide;
  readonly nonce: string;
  readonly timestamp: number;
}

export interface DigestProof {
  readonly publicKey: string;
  readonly signature: string;
}

/** A digest goes in, a signature comes out. Tests substitute this; the browser uses the wallet. */
export type DigestSigner = (digest: Uint8Array) => Promise<DigestProof>;

const textEncoder = new TextEncoder();

function pushUint32LE(target: number[], value: number): void {
  if (!Number.isSafeInteger(value) || value < 0 || value > 0xffff_ffff) {
    throw new Error("A signed field does not fit in the 32 bits its layout gives it.");
  }
  target.push(value & 0xff, (value >>> 8) & 0xff, (value >>> 16) & 0xff, (value >>> 24) & 0xff);
}

function pushUint64LE(target: number[], value: number): void {
  if (!Number.isSafeInteger(value) || value < 0) {
    throw new Error("A signed integer field must be a non-negative safe integer.");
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

function pushDomain(target: number[], domain: string): void {
  for (const byte of textEncoder.encode(domain)) target.push(byte);
}

function hexToBytes(hex: string): Uint8Array {
  if (!/^(?:[0-9a-f]{2})+$/.test(hex)) throw new Error("A payload the event commits to must be hex.");
  const bytes = new Uint8Array(hex.length / 2);
  for (let index = 0; index < bytes.length; index++) {
    bytes[index] = Number.parseInt(hex.slice(index * 2, index * 2 + 2), 16);
  }
  return bytes;
}

/**
 * The declaration both players sign: the creator to declare, the opponent to accept.
 *
 * Both sign the same message — the four ids plus the creator's nonce and timestamp — so the two rows the service
 * stores are two signatures over one statement rather than two statements that happen to agree.
 */
export function buildMatchPreimage(terms: MatchDeclarationTerms): Uint8Array {
  const preimage: number[] = [];
  pushDomain(preimage, terms.mode === undefined ? GAME_MATCH_DOMAIN : GAME_MATCH_DOMAIN_V2);
  pushLengthPrefixed(preimage, terms.gameId);
  pushUint32LE(preimage, terms.chainId);
  pushLengthPrefixed(preimage, terms.matchId);
  pushLengthPrefixed(preimage, terms.white);
  pushLengthPrefixed(preimage, terms.black);
  // Only the second message has a ruleset: the first is Classic by definition, and writing one there would be a
  // second spelling of the same statement.
  if (terms.mode !== undefined) pushLengthPrefixed(preimage, terms.mode);
  pushLengthPrefixed(preimage, terms.nonce);
  pushUint64LE(preimage, terms.timestamp);
  return new Uint8Array(preimage);
}

export function matchDigest(terms: MatchDeclarationTerms): Uint8Array {
  return sha3_256(buildMatchPreimage(terms));
}

/** The start: no players named, because the match already names them. */
export function buildStartPreimage(terms: MatchStartTerms): Uint8Array {
  const preimage: number[] = [];
  pushDomain(preimage, GAME_START_DOMAIN);
  pushLengthPrefixed(preimage, terms.gameId);
  pushUint32LE(preimage, terms.chainId);
  pushLengthPrefixed(preimage, terms.matchId);
  pushLengthPrefixed(preimage, terms.nonce);
  pushUint64LE(preimage, terms.timestamp);
  return new Uint8Array(preimage);
}

export function startDigest(terms: MatchStartTerms): Uint8Array {
  return sha3_256(buildStartPreimage(terms));
}

/** One ply. The ply number is inside the signature, so a move cannot be replayed at another point in the game. */
export function buildMovePreimage(terms: MatchMoveTerms): Uint8Array {
  if (!Number.isInteger(terms.ply) || terms.ply < 1 || terms.ply > MAX_MATCH_PLIES) {
    throw new Error(`A ply is numbered 1 to ${MAX_MATCH_PLIES}.`);
  }
  if (!/^[a-h][1-8][a-h][1-8][qrbn]?$/.test(terms.move)) {
    throw new Error("A signed move is UCI: e2e4, or e7e8q for a promotion.");
  }
  const preimage: number[] = [];
  pushDomain(preimage, GAME_MOVE_DOMAIN);
  pushLengthPrefixed(preimage, terms.gameId);
  pushUint32LE(preimage, terms.chainId);
  pushLengthPrefixed(preimage, terms.matchId);
  pushUint32LE(preimage, terms.ply);
  pushLengthPrefixed(preimage, terms.move);
  pushLengthPrefixed(preimage, terms.nonce);
  pushUint64LE(preimage, terms.timestamp);
  return new Uint8Array(preimage);
}

export function moveDigest(terms: MatchMoveTerms): Uint8Array {
  return sha3_256(buildMovePreimage(terms));
}

/**
 * The commitment that binds an event to one position: SHA3-256 over the `result/v1` payload the referee replays.
 *
 * The payload appears once, length-prefixed. An event that committed to a different game, chain or match could not
 * produce this digest, which is what stops a result being filed against someone else's board.
 */
export function stateCommitment(
  gameId: string,
  chainId: number,
  matchId: string,
  payloadHex: string,
): Uint8Array {
  const payload = hexToBytes(payloadHex.toLowerCase());
  const preimage: number[] = [];
  pushDomain(preimage, GAME_STATE_DOMAIN);
  pushLengthPrefixed(preimage, gameId);
  pushUint32LE(preimage, chainId);
  pushLengthPrefixed(preimage, matchId);
  pushUint32LE(preimage, payload.length);
  for (const byte of payload) preimage.push(byte);
  return sha3_256(new Uint8Array(preimage));
}

/** Whether this kind of event carries the signer's side. An agreed draw is signed by both players, so it names none. */
export function carriesSide(kind: MatchEventKind): boolean {
  return kind !== "draw_agreed";
}

/**
 * An ending: resign, agreed draw, or a reported result.
 *
 * The commitment goes in as 32 raw bytes, not length-prefixed — it is fixed size and the Rust writes it straight into
 * the hasher, so a prefix here would produce a digest nothing can verify.
 */
export function buildEventPreimage(terms: MatchEventTerms): Uint8Array {
  const commitment = terms.commitment;
  if (commitment.length !== 32) throw new Error("An event commits to a 32-byte state.");
  const preimage: number[] = [];
  pushDomain(preimage, GAME_EVENT_DOMAIN);
  pushLengthPrefixed(preimage, terms.kind);
  pushLengthPrefixed(preimage, terms.gameId);
  pushUint32LE(preimage, terms.chainId);
  pushLengthPrefixed(preimage, terms.matchId);
  for (const byte of commitment) preimage.push(byte);
  pushLengthPrefixed(preimage, terms.white);
  pushLengthPrefixed(preimage, terms.black);
  if (carriesSide(terms.kind)) preimage.push(terms.side);
  pushLengthPrefixed(preimage, terms.nonce);
  pushUint64LE(preimage, terms.timestamp);
  return new Uint8Array(preimage);
}

export function eventDigest(terms: MatchEventTerms): Uint8Array {
  return sha3_256(buildEventPreimage(terms));
}

/** Hex, and only hex: a wallet answering in the transaction shape would otherwise fail at the service. */
function isDigestProof(value: unknown): value is { public_key: string; signature: string } {
  if (!value || typeof value !== "object") return false;
  const proof = value as { public_key?: unknown; signature?: unknown };
  return (
    typeof proof.public_key === "string" &&
    /^[0-9a-f]+$/.test(proof.public_key) &&
    typeof proof.signature === "string" &&
    /^[0-9a-f]+$/.test(proof.signature)
  );
}

/** The wallet's `ultranet_signGameEvent` as a signer this module can use. */
export function providerEventSigner(provider: UltraWalletProvider): DigestSigner {
  return async (digest) => {
    const signed = await provider.request({
      method: ULTRA_WALLET_SIGN_GAME_EVENT,
      params: { digest: Array.from(digest) },
    });
    if (!isDigestProof(signed)) throw new Error("The wallet returned a proof this client cannot read.");
    return { publicKey: signed.public_key, signature: signed.signature };
  };
}

/**
 * The browser-held key answering `ultranet_signGameEvent`.
 *
 * `signDilithium5` is called directly rather than through a one-shot helper: one player action is one digest, but a
 * flow signs several in a row (declare, stake, start, then a ply per move), and wiping the key pair after the first
 * would leave the rest unsigned.
 */
export function createLocalGameEventProvider(
  getMaterial: () => LocalWalletKeyMaterial | null,
): UltraWalletProvider {
  return {
    async request(request) {
      if (request.method !== ULTRA_WALLET_SIGN_GAME_EVENT) {
        throw new Error("This local wallet only signs player-action digests.");
      }
      const material = getMaterial();
      if (!material) throw new Error("The local wallet is locked. Unlock it before signing a match action.");
      const digest = new Uint8Array(request.params.digest);
      if (digest.length !== 32) throw new Error("A player action signs a 32-byte digest.");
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

/** The wire shape of one proof, `{public_key, signature}`, which is what every PvP route reads. */
export function proofOf(proof: DigestProof): { public_key: JsonByteArray | string; signature: string } {
  return { public_key: proof.publicKey, signature: proof.signature };
}

/** Whether a timestamp is inside the window the service accepts, with `slack` seconds of tolerance for a slow clock. */
export function timestampWithinWindow(
  timestamp: number,
  now = Math.floor(Date.now() / 1_000),
  slack = 30,
): boolean {
  return Math.abs(now - timestamp) <= PROOF_WINDOW_SECONDS - slack;
}
