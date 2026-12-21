import { MAX_FEN_BYTES, START_FEN, parseFen, toFen, type ChessGame, type Colour } from "@/lib/chess-rules";

/**
 * The `result/v1` payload a finished Ultra Chess game is reported with.
 *
 * This is the payload half of the referee's format (`docs/ULTRACHESS_REFEREE_SPEC_V1.md` §2), built from the game
 * `chess-rules.ts` already holds: the same moves the board played, the same starting position, in the byte layout
 * the service's referee reads. Nothing here decides a result — `chess-rules.ts` decided it, and the referee will
 * decide it again from these bytes. The builder's only job is to say the game in the referee's language, exactly.
 *
 * Two things are deliberately not done here:
 *
 * * The ABI frame is **not** what the service's `POST /api/games/chess/results` wants. That route takes the
 *   payload and builds the frame itself from the submitting address, so the frame is only used to prove the bytes
 *   against the pinned vectors. {@link frameResultPayload} exists for that proof.
 * * A Random start is never generated. It arrives as a FEN the service issued, was validated by `parseFen`, and
 *   travels here as the `FEN_START` flag plus the field; a Classic start is implied by the flag being clear and
 *   costs no bytes.
 */

/** Payload version and the game id Ultra Chess carries. A different version is a different format, never a reuse. */
export const RESULT_PAYLOAD_VERSION = 1;
export const RESULT_GAME_CHESS = 2;
/** The fixed header: version, game, chain u32, day u32, side, flags, claimed, move count u16. */
export const RESULT_HEADER_BYTES = 15;
/** The most moves a payload may carry (the referee refuses 1,301). */
export const RESULT_MAX_MOVES = 1_300;
/** Keeps the calendar arithmetic finite, as the service's own payload check does. */
export const RESULT_MAX_DAY = 3_650_000;
/**
 * The AppChain Ultra Chess is registered on. Carried and committed by the payload; the service refuses a report
 * whose payload names another chain, because a game on one chain cannot be verified against another's identity.
 */
export const CHESS_CHAIN_ID = 3;
/** Bit 0: the game began from the FEN this payload carries. */
export const RESULT_FLAG_FEN_START = 1;
/** Bit 1: the players agreed a draw. Only ever with a `draw` claim. */
export const RESULT_FLAG_DRAW_AGREED = 2;

/** The claim the reporting side makes. Committed by the payload, never believed by the referee. */
export type ClaimedResult = "unfinished" | "win" | "loss" | "draw";

/** The claim the service's reported result implies: a win, from the player's side. */
export const CLAIM_WIN_CODE = 1;
const CLAIM_CODES: Readonly<Record<ClaimedResult, number>> = {
  unfinished: 0,
  win: CLAIM_WIN_CODE,
  loss: 2,
  draw: 3,
};

/** Why a payload could not be built. Thrown rather than returned: an impossible request is a bug in the caller. */
export class ResultPayloadError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "ResultPayloadError";
  }
}

export interface ResultPayloadOptions {
  /** The game as the board played it: the start position, the moves, the position they reach. */
  readonly game: ChessGame;
  /** The AppChain the game belongs to. Carried and committed; the referee does not adjudicate on it. */
  readonly chainId: number;
  /** Days since 1970-01-01, as the service's own `day` field counts them. */
  readonly day: number;
  /** The side the submitting address played. The report route requires White. */
  readonly playerSide: Colour;
  readonly claimed: ClaimedResult;
  /** The protocol's record of a draw by agreement. Requires `claimed: "draw"`. */
  readonly drawAgreed?: boolean;
}

/**
 * The payload for a game, or a thrown `ResultPayloadError` for a request that cannot be one.
 *
 * The start position is carried only when it is not the standard one: a Classic game pays nothing to say "the
 * usual start", and a Random game cannot be replayed without its issued FEN.
 */
export function buildResultPayload(options: ResultPayloadOptions): Uint8Array {
  const { game } = options;
  const chainId = requireInteger(options.chainId, "chainId", 1, 0xffff_ffff);
  const day = requireInteger(options.day, "day", 0, RESULT_MAX_DAY);
  if (options.playerSide !== 0 && options.playerSide !== 1) {
    throw new ResultPayloadError("playerSide must be WHITE or BLACK.");
  }
  const claim = CLAIM_CODES[options.claimed];
  if (claim === undefined) throw new ResultPayloadError(`\`${options.claimed}\` is not a result claim.`);
  const drawAgreed = options.drawAgreed === true;
  if (drawAgreed && options.claimed !== "draw") {
    throw new ResultPayloadError("A draw agreement can only accompany a draw claim.");
  }
  if (game.moves.length > RESULT_MAX_MOVES) {
    throw new ResultPayloadError(`A payload carries at most ${RESULT_MAX_MOVES} moves.`);
  }

  const fen = toFen(game.start);
  const withFen = fen !== START_FEN;
  if (withFen) {
    // The referee refuses a FEN it cannot read, so a payload carrying one it would refuse is never built: the
    // failure is the board's, and it is said here rather than at the service.
    if (parseFen(fen) === null) throw new ResultPayloadError("The game's starting position is not a FEN the referee reads.");
    if (fen.length > MAX_FEN_BYTES) throw new ResultPayloadError(`A FEN is at most ${MAX_FEN_BYTES} bytes.`);
    // The parser only accepts ASCII, so the character count is the byte count.
  }

  const fenBytes = withFen ? fen.length : 0;
  const size = RESULT_HEADER_BYTES + (withFen ? 1 + fenBytes : 0) + game.moves.length * 3;
  const bytes = new Uint8Array(size);
  const view = new DataView(bytes.buffer);
  bytes[0] = RESULT_PAYLOAD_VERSION;
  bytes[1] = RESULT_GAME_CHESS;
  view.setUint32(2, chainId, true);
  view.setUint32(6, day, true);
  bytes[10] = options.playerSide;
  bytes[11] = (withFen ? RESULT_FLAG_FEN_START : 0) | (drawAgreed ? RESULT_FLAG_DRAW_AGREED : 0);
  bytes[12] = claim;
  view.setUint16(13, game.moves.length, true);

  let cursor = RESULT_HEADER_BYTES;
  if (withFen) {
    bytes[cursor] = fenBytes;
    cursor += 1;
    for (let index = 0; index < fenBytes; index += 1) bytes[cursor + index] = fen.charCodeAt(index);
    cursor += fenBytes;
  }
  for (const move of game.moves) {
    bytes[cursor] = move.from;
    bytes[cursor + 1] = move.to;
    bytes[cursor + 2] = move.promotion;
    cursor += 3;
  }
  return bytes;
}

/** The payload as lowercase hex — the form the service's request body takes. */
export function resultPayloadHex(options: ResultPayloadOptions): string {
  return toHex(buildResultPayload(options));
}

/**
 * The ABI input frame the referee is run against: `abi || player[32] || u32le(payload length) || payload`.
 *
 * The report route does not take this: it takes the payload and builds the frame from the submitting address. This
 * exists so the builder can be proved against the pinned vectors, which are frames.
 */
export function frameResultPayload(payload: Uint8Array, addressHex: string): Uint8Array {
  if (!/^[0-9a-fA-F]{64}$/.test(addressHex)) {
    throw new ResultPayloadError("An address is 64 hexadecimal characters.");
  }
  const frame = new Uint8Array(37 + payload.length);
  frame[0] = 1;
  for (let index = 0; index < 32; index += 1) {
    frame[1 + index] = Number.parseInt(addressHex.slice(index * 2, index * 2 + 2), 16);
  }
  new DataView(frame.buffer).setUint32(33, payload.length, true);
  frame.set(payload, 37);
  return frame;
}

/** Lowercase hex, the form this repository writes every digest and payload in. */
export function toHex(bytes: Uint8Array): string {
  let hex = "";
  for (const byte of bytes) hex += byte.toString(16).padStart(2, "0");
  return hex;
}

function requireInteger(value: number, name: string, min: number, max: number): number {
  if (!Number.isInteger(value) || value < min || value > max) {
    throw new ResultPayloadError(`${name} must be an integer between ${min} and ${max}.`);
  }
  return value;
}
