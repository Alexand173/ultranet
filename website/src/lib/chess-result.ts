import {
  MAX_FEN_BYTES,
  START_FEN,
  VARIANT_ANTI,
  parseFen,
  toFen,
  type ChessGame,
  type Colour,
  type Variant,
} from "@/lib/chess-rules";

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
export const RESULT_PAYLOAD_VERSION_V1 = 1;
export const RESULT_PAYLOAD_VERSION_V2 = 2;
export const RESULT_GAME_CHESS = 2;
/** v1's fixed header: version, game, chain u32, day u32, side, flags, claimed, move count u16. */
export const RESULT_HEADER_BYTES_V1 = 15;
/**
 * v2's header: the same, plus the variant byte after the side. Everything from the flags onward moves one place up,
 * which is why a v2 payload written at v1's offsets is a different request rather than a cosmetic difference.
 */
export const RESULT_HEADER_BYTES_V2 = 16;
/** `result/v1`'s header, under the name it has always had. */
export const RESULT_HEADER_BYTES = RESULT_HEADER_BYTES_V1;
/** `result/v1`, under the name it has always had. */
export const RESULT_PAYLOAD_VERSION = RESULT_PAYLOAD_VERSION_V1;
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
/** Bit 1: the players agreed a draw. Only ever with a `draw` claim, and only in `result/v1`. */
export const RESULT_FLAG_DRAW_AGREED = 2;
/**
 * The standard start as Anti-Chess spells it: the same pieces with no castling rights, because that ruleset has no
 * castling. It is what an anti game must have begun from, and it is never written into a payload.
 */
const STANDARD_ANTI_START_FEN = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w - - 0 1";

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
  /** The protocol's record of a draw by agreement. Requires `claimed: "draw"`, and does not exist in v2. */
  readonly drawAgreed?: boolean;
  /**
   * The ruleset to name in the payload. Omitted means `result/v1`, which carries no variant and means Classic.
   *
   * Giving it — including `VARIANT_CLASSIC` — asks for `result/v2`. Naming the variant is the whole difference
   * between the two versions, so a payload that names it is a v2 payload even when the name says "classic".
   */
  readonly variant?: Variant;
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

  const variant = options.variant;
  const isV2 = variant !== undefined;
  // The variant a payload names must be the ruleset the board actually played under, or the referee would judge the
  // moves by rules that never applied to them — a refusal the service would report as a bad game, not a bad build.
  if (isV2 && variant !== game.start.variant) {
    throw new ResultPayloadError("A payload's variant must be the ruleset the game was played under.");
  }
  // v2 removed the agreement flag. There is no bit to set, and setting an undefined one is a refusal.
  if (isV2 && drawAgreed) {
    throw new ResultPayloadError("result/v2 has no draw-agreement flag: claim the draw without it.");
  }

  const fen = toFen(game.start);
  // Anti-Chess starts from the standard position — the referee refuses a start in an anti payload — so an anti
  // payload never carries one, and a game that began anywhere else is refused here rather than at the service. The
  // anti start's own FEN reads `-` where the classic start reads `KQkq`, so it is compared against its own spelling
  // rather than against `START_FEN`.
  if (isV2 && variant === VARIANT_ANTI) {
    if (fen !== STANDARD_ANTI_START_FEN) {
      throw new ResultPayloadError("Anti-Chess starts from the standard position; a payload cannot carry another.");
    }
  }
  const withFen = isV2 && variant === VARIANT_ANTI ? false : fen !== START_FEN;
  if (withFen) {
    // The referee refuses a FEN it cannot read, so a payload carrying one it would refuse is never built: the
    // failure is the board's, and it is said here rather than at the service.
    if (parseFen(fen, game.start.variant) === null) {
      throw new ResultPayloadError("The game's starting position is not a FEN the referee reads.");
    }
    if (fen.length > MAX_FEN_BYTES) throw new ResultPayloadError(`A FEN is at most ${MAX_FEN_BYTES} bytes.`);
    // The parser only accepts ASCII, so the character count is the byte count.
  }

  // v2 is one byte longer, and every field after the player sits one place further along.
  const header = isV2 ? RESULT_HEADER_BYTES_V2 : RESULT_HEADER_BYTES_V1;
  const flagsAt = isV2 ? 12 : 11;
  const claimedAt = isV2 ? 13 : 12;
  const pliesAt = isV2 ? 14 : 13;
  const variantAt = 11;

  const fenBytes = withFen ? fen.length : 0;
  const size = header + (withFen ? 1 + fenBytes : 0) + game.moves.length * 3;
  const bytes = new Uint8Array(size);
  const view = new DataView(bytes.buffer);
  bytes[0] = isV2 ? RESULT_PAYLOAD_VERSION_V2 : RESULT_PAYLOAD_VERSION_V1;
  bytes[1] = RESULT_GAME_CHESS;
  view.setUint32(2, chainId, true);
  view.setUint32(6, day, true);
  bytes[10] = options.playerSide;
  if (isV2) bytes[variantAt] = variant;
  bytes[flagsAt] = withFen ? RESULT_FLAG_FEN_START : 0;
  if (!isV2) bytes[flagsAt] |= drawAgreed ? RESULT_FLAG_DRAW_AGREED : 0;
  bytes[claimedAt] = claim;
  view.setUint16(pliesAt, game.moves.length, true);

  let cursor = header;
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
