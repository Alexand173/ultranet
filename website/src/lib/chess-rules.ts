import { sha3_256 } from "@noble/hashes/sha3.js";

/**
 * Ultra Chess's rules, in the browser.
 *
 * This is a port of the referee the service executes — `adapters/chess-referee/src/board.rs` for the rules and
 * `referee.rs` for the payload and the verdict — so the web client can show a legal move list, refuse a move the
 * pieces do not allow, and know when a game is over. The port exists for one reason: the phone and the web must
 * agree with the module that judges the result, or a game that looked finished in the browser is refused when it
 * is reported. `chess-rules.test.ts` proves the agreement against the 19 pinned vectors rather than asserting it.
 *
 * ## Modes
 *
 * Two modes are in scope, and they are the same rules:
 *
 * * **Classic** — the standard start.
 * * **Random** — the same rules from a shuffled back rank. The starting position is supplied as a FEN by the
 *   service and only *validated* here; this module never generates one. Nothing else differs: the starting
 *   position's castling field is `-`, so no castling is generated, exactly as the referee treats it.
 *
 * Anti-Chess is deliberately absent. It needs a variant byte the referee's payload does not carry, so a browser
 * that played it would produce a game no verifier can read.
 *
 * ## What is faithful and what is not
 *
 * Faithful: square numbering (`a1 = 0`, file-major, white's back rank first), the piece encoding
 * (`colour << 3 | kind`), pseudo-legal generation, the "make the move and ask whether the king is attacked"
 * legality test, the 128-bit Zobrist repetition key, the FEN checks, the adjudication order, and the 38-byte
 * verdict with its SHA3-256 digests.
 *
 * Not carried: the fuel accounting, the input/output regions and the ABI's negative return. Those belong to the
 * host that runs the module, not to the rules. `judgeFrame` answers with the refusal verdict for any frame it
 * cannot read, which is what the guest does for everything except a frame whose length is negative or past the
 * input region — a case a caller of this function cannot express.
 *
 * Nothing here reads a clock, a random source, storage or the network, and nothing mutates an argument: given the
 * same bytes it answers the same bytes, which is the property a referee is.
 */

// ── colours, pieces and squares ────────────────────────────────────────────────────────────────────────────

/** White. The colour bits are the high bits of a piece byte: `colour << 3 | kind`. */
export const WHITE = 0;
/** Black. */
export const BLACK = 1;
/** Which side a piece belongs to — the two values above. */
export type Colour = typeof WHITE | typeof BLACK;

/** An empty square. */
export const EMPTY = 0;
export const PAWN = 1;
export const KNIGHT = 2;
export const BISHOP = 3;
export const ROOK = 4;
export const QUEEN = 5;
export const KING = 6;

/** Castling-right bits, in the order the FEN field uses them. */
export const CASTLE_WHITE_KING = 1;
export const CASTLE_WHITE_QUEEN = 2;
export const CASTLE_BLACK_KING = 4;
export const CASTLE_BLACK_QUEEN = 8;
/** All four rights, which is what a move starts by keeping. */
export const ALL_CASTLING_RIGHTS = 15;

/** No en passant target. `64` is outside the board, so it cannot be confused with a square. */
export const NO_SQUARE = 64;

/** The promotion codes the payload (and therefore a move) uses: `0` none, then queen, rook, bishop, knight. */
export const PROMOTION_NONE = 0;
export const PROMOTION_QUEEN = 1;
export const PROMOTION_ROOK = 2;
export const PROMOTION_BISHOP = 3;
export const PROMOTION_KNIGHT = 4;
/** The four pieces a pawn may become, in the order the payload numbers them. */
export const PROMOTION_CODES = [PROMOTION_QUEEN, PROMOTION_ROOK, PROMOTION_BISHOP, PROMOTION_KNIGHT] as const;
/** A payload promotion code: `0` for an ordinary move, `1..4` when a pawn reaches the last rank. */
export type Promotion = 0 | 1 | 2 | 3 | 4;

/** The standard start, as the FEN parser reads it. */
export const START_FEN = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

/** The longest FEN these rules accept. A longer one is refused rather than truncated. */
export const MAX_FEN_BYTES = 92;

/** A move as the payload carries it: two squares and a promotion code. Castling is the king's two-square move. */
export interface Move {
  readonly from: number;
  readonly to: number;
  readonly promotion: Promotion;
}

/**
 * A whole position: what is on the board and everything that decides what may happen next.
 *
 * `squares` is indexed `rank * 8 + file` with rank 0 being rank 1, so `a1 = 0`, `h1 = 7`, `a8 = 56`, `h8 = 63`.
 * The array is never mutated once a position exists; every move produces a new one, which is what lets a caller
 * keep a history without copying it first.
 */
export interface Position {
  readonly squares: Uint8Array;
  /** The side to move: {@link WHITE} or {@link BLACK}. */
  readonly sideToMove: Colour;
  /** The castling rights still held, as the four bits above. */
  readonly castlingRights: number;
  /** The en passant target square, or {@link NO_SQUARE}. */
  readonly enPassant: number;
  /** Plies since the last capture or pawn move — the fifty-move counter. */
  readonly halfmoveClock: number;
  /** The FEN's move number. Bookkeeping only: it changes nothing about what may be played. */
  readonly fullmoveNumber: number;
}

/** The opponent of `colour`. */
export function opponent(colour: Colour): Colour {
  return colour === WHITE ? BLACK : WHITE;
}

/** The square's file, `0..7` for `a..h`. */
export function fileOf(square: number): number {
  return square & 7;
}

/** The square's rank, `0..7` for ranks 1..8. */
export function rankOf(square: number): number {
  return square >> 3;
}

/** The square at `file`, `rank`, both counted from zero. */
export function squareOf(file: number, rank: number): number {
  return rank * 8 + file;
}

/** The algebraic name of a square: `squareName(12)` is `"e2"`. */
export function squareName(square: number): string {
  return `${"abcdefgh"[fileOf(square)]}${rankOf(square) + 1}`;
}

/** The square an algebraic name refers to, or `null` when the name is not one of `a1`..`h8`. */
export function parseSquare(name: string): number | null {
  if (name.length !== 2) return null;
  const file = name.charCodeAt(0) - 97;
  const rank = name.charCodeAt(1) - 49;
  return inBounds(file, rank) ? squareOf(file, rank) : null;
}

/** The piece byte for a colour and a kind. */
export function piece(colour: Colour, kind: number): number {
  return (colour << 3) | kind;
}

/** The colour of a piece byte. */
export function colourOf(pieceByte: number): Colour {
  return (pieceByte >> 3) as Colour;
}

/** The kind of a piece byte — one of the six constants above, or `0` for an empty square. */
export function kindOf(pieceByte: number): number {
  return pieceByte & 7;
}

/** What stands on `square`, as a piece byte (`0` when the square is empty). */
export function pieceAt(position: Position, square: number): number {
  return position.squares[square];
}

function inBounds(file: number, rank: number): boolean {
  return file >= 0 && file < 8 && rank >= 0 && rank < 8;
}

/**
 * The promotion code as a piece kind.
 *
 * The two numberings are different and both are load-bearing: the protocol numbers the four pieces 1–4 because
 * that is the published format, while the board numbers kinds 1–6 because that is what makes a king detectable.
 * Passing one where the other is meant is the kind of bug that promotes to a pawn, so the translation happens
 * here, once, and nowhere else.
 */
export function kindForPromotion(code: Promotion): number {
  switch (code) {
    case PROMOTION_QUEEN:
      return QUEEN;
    case PROMOTION_ROOK:
      return ROOK;
    case PROMOTION_BISHOP:
      return BISHOP;
    case PROMOTION_KNIGHT:
      return KNIGHT;
    default:
      return EMPTY;
  }
}

// ── repetition keying ──────────────────────────────────────────────────────────────────────────────────────

/** A position's 128-bit repetition key, carried as one `bigint`. Two equal keys are the same position. */
export type PositionKey = bigint;

const U64 = 0xffffffffffffffffn;
const KEY_SEED = 0x556c747261436865n; // "UltraChe"
const KEY_SEPARATOR = 0xa5a5a5a5a5a5a5a5n;

/** Deterministic 64-bit mixing. Masked to 64 bits, so two builders get byte-identical tables. */
function mix(counter: bigint, seed: bigint): bigint {
  let z = (counter * 0x9e3779b97f4a7c15n + seed) & U64;
  z = ((z ^ (z >> 30n)) * 0xbf58476d1ce4e5b9n) & U64;
  z = ((z ^ (z >> 27n)) * 0x94d049bb133111ebn) & U64;
  return (z ^ (z >> 31n)) & U64;
}

/**
 * The two halves of the key, one entry per (piece, square).
 *
 * Indexed `pieceIndex * 64 + square`, exactly as the guest indexes its table: the two colours of a kind share no
 * entry, because `pieceIndex` folds the colour into the row.
 */
const PIECE_KEYS_FIRST = new Array<bigint>(12 * 64);
const PIECE_KEYS_SECOND = new Array<bigint>(12 * 64);
for (let index = 0; index < 12; index += 1) {
  for (let square = 0; square < 64; square += 1) {
    const counter = BigInt(index * 64 + square);
    PIECE_KEYS_FIRST[index * 64 + square] = mix(counter, KEY_SEED);
    PIECE_KEYS_SECOND[index * 64 + square] = mix(counter, KEY_SEED ^ KEY_SEPARATOR);
  }
}

const CASTLING_KEYS_FIRST = new Array<bigint>(16);
const CASTLING_KEYS_SECOND = new Array<bigint>(16);
for (let rights = 0; rights < 16; rights += 1) {
  CASTLING_KEYS_FIRST[rights] = mix(1000n + BigInt(rights), KEY_SEED);
  CASTLING_KEYS_SECOND[rights] = mix(1000n + BigInt(rights), KEY_SEED ^ KEY_SEPARATOR);
}

const EN_PASSANT_KEYS_FIRST = new Array<bigint>(8);
const EN_PASSANT_KEYS_SECOND = new Array<bigint>(8);
for (let file = 0; file < 8; file += 1) {
  EN_PASSANT_KEYS_FIRST[file] = mix(2000n + BigInt(file), KEY_SEED);
  EN_PASSANT_KEYS_SECOND[file] = mix(2000n + BigInt(file), KEY_SEED ^ KEY_SEPARATOR);
}

const SIDE_KEY_FIRST = mix(3000n, KEY_SEED);
const SIDE_KEY_SECOND = mix(3000n, KEY_SEED ^ KEY_SEPARATOR);

/** `0..11`, so the two colours of a kind share no row. Only called for a non-empty square. */
function pieceIndex(pieceByte: number): number {
  return colourOf(pieceByte) * 6 + kindOf(pieceByte) - 1;
}

/**
 * The file of the en passant target, if the side to move has a pawn that could capture onto it.
 *
 * Conditional on purpose: two positions that differ only by an unusable en passant square are the *same* position
 * under the repetition rule. The capture's own legality is not tested, which can only ever make two positions
 * count as different that FIDE would call the same — the conservative direction, since it under-reports
 * repetition rather than inventing a draw.
 */
function enPassantFile(position: Position): number | null {
  if (position.enPassant >= NO_SQUARE) return null;
  const targetFile = fileOf(position.enPassant);
  const targetRank = rankOf(position.enPassant);
  // The capturing pawn stands one rank behind the target: white captures upwards, black downwards.
  const behind = position.sideToMove === WHITE ? -1 : 1;
  for (const offset of [-1, 1]) {
    const file = targetFile + offset;
    const rank = targetRank + behind;
    if (inBounds(file, rank) && position.squares[squareOf(file, rank)] === piece(position.sideToMove, PAWN)) {
      return targetFile;
    }
  }
  return null;
}

/** The 128-bit key of a position: placement, side to move, castling rights and any usable en passant file. */
export function positionKey(position: Position): PositionKey {
  let first = 0n;
  let second = 0n;
  for (let square = 0; square < 64; square += 1) {
    const pieceByte = position.squares[square];
    if (pieceByte !== EMPTY) {
      const index = pieceIndex(pieceByte) * 64 + square;
      first ^= PIECE_KEYS_FIRST[index];
      second ^= PIECE_KEYS_SECOND[index];
    }
  }
  if (position.sideToMove === BLACK) {
    first ^= SIDE_KEY_FIRST;
    second ^= SIDE_KEY_SECOND;
  }
  const rights = position.castlingRights & ALL_CASTLING_RIGHTS;
  first ^= CASTLING_KEYS_FIRST[rights];
  second ^= CASTLING_KEYS_SECOND[rights];
  const file = enPassantFile(position);
  if (file !== null) {
    first ^= EN_PASSANT_KEYS_FIRST[file];
    second ^= EN_PASSANT_KEYS_SECOND[file];
  }
  return (first << 64n) | second;
}

// ── attacks ────────────────────────────────────────────────────────────────────────────────────────────────

const KNIGHT_STEPS: ReadonlyArray<readonly [number, number]> = [
  [1, 2],
  [2, 1],
  [2, -1],
  [1, -2],
  [-1, -2],
  [-2, -1],
  [-2, 1],
  [-1, 2],
];
const KING_STEPS: ReadonlyArray<readonly [number, number]> = [
  [1, 0],
  [1, 1],
  [0, 1],
  [-1, 1],
  [-1, 0],
  [-1, -1],
  [0, -1],
  [1, -1],
];
const ROOK_DIRECTIONS: ReadonlyArray<readonly [number, number]> = [
  [1, 0],
  [-1, 0],
  [0, 1],
  [0, -1],
];
const BISHOP_DIRECTIONS: ReadonlyArray<readonly [number, number]> = [
  [1, 1],
  [1, -1],
  [-1, 1],
  [-1, -1],
];

/** The first piece met walking from `file`, `rank` in one direction, or `EMPTY` when the ray leaves the board. */
function firstPieceOnRay(position: Position, file: number, rank: number, df: number, dr: number): number {
  let f = file + df;
  let r = rank + dr;
  while (inBounds(f, r)) {
    const pieceByte = position.squares[squareOf(f, r)];
    if (pieceByte !== EMPTY) return pieceByte;
    f += df;
    r += dr;
  }
  return EMPTY;
}

/** Whether `square` is attacked by any piece of colour `by`. */
export function isAttacked(position: Position, square: number, by: Colour): boolean {
  const file = fileOf(square);
  const rank = rankOf(square);

  // Pawns. A white pawn attacks towards rank 8, so an attacker sits one rank below the square.
  const pawnRank = by === WHITE ? rank - 1 : rank + 1;
  for (const offset of [-1, 1]) {
    const f = file + offset;
    if (inBounds(f, pawnRank) && position.squares[squareOf(f, pawnRank)] === piece(by, PAWN)) return true;
  }
  for (const [df, dr] of KNIGHT_STEPS) {
    const f = file + df;
    const r = rank + dr;
    if (inBounds(f, r) && position.squares[squareOf(f, r)] === piece(by, KNIGHT)) return true;
  }
  for (const [df, dr] of KING_STEPS) {
    const f = file + df;
    const r = rank + dr;
    if (inBounds(f, r) && position.squares[squareOf(f, r)] === piece(by, KING)) return true;
  }
  for (const [df, dr] of ROOK_DIRECTIONS) {
    const slider = firstPieceOnRay(position, file, rank, df, dr);
    if (slider !== EMPTY && colourOf(slider) === by && (kindOf(slider) === ROOK || kindOf(slider) === QUEEN)) {
      return true;
    }
  }
  for (const [df, dr] of BISHOP_DIRECTIONS) {
    const slider = firstPieceOnRay(position, file, rank, df, dr);
    if (slider !== EMPTY && colourOf(slider) === by && (kindOf(slider) === BISHOP || kindOf(slider) === QUEEN)) {
      return true;
    }
  }
  return false;
}

/** The square of `colour`'s king, or `null` when it is not on the board. */
export function kingSquare(position: Position, colour: Colour): number | null {
  for (let square = 0; square < 64; square += 1) {
    if (position.squares[square] === piece(colour, KING)) return square;
  }
  return null;
}

/** Whether `side`'s king is attacked. Defaults to the side to move, which is what "in check" means. */
export function isInCheck(position: Position, side: Colour = position.sideToMove): boolean {
  const king = kingSquare(position, side);
  // A position without its own king cannot be checked; the FEN parser refuses such a position, so this is only
  // reachable from a bug, and answering "no" keeps the caller's next step deterministic.
  return king === null ? false : isAttacked(position, king, opponent(side));
}

// ── move generation ────────────────────────────────────────────────────────────────────────────────────────

/**
 * Every move the pieces allow for the side to move, before the mover's own king is consulted.
 *
 * Castling is generated only when its extra conditions hold, because they are not implied by "the king is not
 * attacked afterwards". A pawn reaching the last rank yields four moves, one per piece, because the payload wants
 * the piece named.
 */
export function pseudoLegalMoves(position: Position): Move[] {
  const moves: Move[] = [];
  const side = position.sideToMove;
  for (let from = 0; from < 64; from += 1) {
    const pieceByte = position.squares[from];
    if (pieceByte === EMPTY || colourOf(pieceByte) !== side) continue;
    switch (kindOf(pieceByte)) {
      case PAWN:
        generatePawn(position, from, side, moves);
        break;
      case KNIGHT:
        generateSteps(position, from, side, KNIGHT_STEPS, moves);
        break;
      case BISHOP:
        generateRays(position, from, side, BISHOP_DIRECTIONS, moves);
        break;
      case ROOK:
        generateRays(position, from, side, ROOK_DIRECTIONS, moves);
        break;
      case QUEEN:
        generateRays(position, from, side, ROOK_DIRECTIONS, moves);
        generateRays(position, from, side, BISHOP_DIRECTIONS, moves);
        break;
      case KING:
        generateSteps(position, from, side, KING_STEPS, moves);
        generateCastling(position, side, moves);
        break;
      default:
        break;
    }
  }
  return moves;
}

function generateSteps(
  position: Position,
  from: number,
  side: Colour,
  steps: ReadonlyArray<readonly [number, number]>,
  moves: Move[],
): void {
  const file = fileOf(from);
  const rank = rankOf(from);
  for (const [df, dr] of steps) {
    const f = file + df;
    const r = rank + dr;
    if (!inBounds(f, r)) continue;
    const to = squareOf(f, r);
    const target = position.squares[to];
    if (target === EMPTY || colourOf(target) !== side) moves.push({ from, to, promotion: PROMOTION_NONE });
  }
}

function generateRays(
  position: Position,
  from: number,
  side: Colour,
  directions: ReadonlyArray<readonly [number, number]>,
  moves: Move[],
): void {
  const file = fileOf(from);
  const rank = rankOf(from);
  for (const [df, dr] of directions) {
    let f = file + df;
    let r = rank + dr;
    while (inBounds(f, r)) {
      const to = squareOf(f, r);
      const target = position.squares[to];
      if (target === EMPTY) {
        moves.push({ from, to, promotion: PROMOTION_NONE });
      } else {
        if (colourOf(target) !== side) moves.push({ from, to, promotion: PROMOTION_NONE });
        break;
      }
      f += df;
      r += dr;
    }
  }
}

function generatePawn(position: Position, from: number, side: Colour, moves: Move[]): void {
  const file = fileOf(from);
  const rank = rankOf(from);
  const forward = side === WHITE ? 1 : -1;
  const startRank = side === WHITE ? 1 : 6;
  const lastRank = side === WHITE ? 7 : 0;

  const one = rank + forward;
  if (inBounds(file, one)) {
    const to = squareOf(file, one);
    if (position.squares[to] === EMPTY) {
      pushPawnMove(moves, from, to, one === lastRank);
      if (rank === startRank) {
        const through = squareOf(file, rank + forward * 2);
        if (position.squares[through] === EMPTY) moves.push({ from, to: through, promotion: PROMOTION_NONE });
      }
    }
  }
  for (const offset of [-1, 1]) {
    const f = file + offset;
    const r = rank + forward;
    if (!inBounds(f, r)) continue;
    const to = squareOf(f, r);
    const target = position.squares[to];
    if (target !== EMPTY && colourOf(target) !== side) {
      pushPawnMove(moves, from, to, r === lastRank);
    } else if (target === EMPTY && to === position.enPassant) {
      // The captured pawn stands beside the destination, not on it, so `applyMove` removes it there.
      moves.push({ from, to, promotion: PROMOTION_NONE });
    }
  }
}

/** A pawn reaching the last rank must promote, and must name the piece: one move per code, never one without. */
function pushPawnMove(moves: Move[], from: number, to: number, promotionRank: boolean): void {
  if (!promotionRank) {
    moves.push({ from, to, promotion: PROMOTION_NONE });
    return;
  }
  for (const code of PROMOTION_CODES) moves.push({ from, to, promotion: code });
}

/**
 * Castling, with the three conditions outside "the destination is not attacked": a right is held, the squares
 * between king and rook are empty, and neither the king's square nor the one it crosses is attacked. The
 * destination is covered by the ordinary legality test, since the king lands there.
 */
function generateCastling(position: Position, side: Colour, moves: Move[]): void {
  const kingHome = side === WHITE ? 4 : 60;
  const kingRight = side === WHITE ? CASTLE_WHITE_KING : CASTLE_BLACK_KING;
  const queenRight = side === WHITE ? CASTLE_WHITE_QUEEN : CASTLE_BLACK_QUEEN;
  const rank = side === WHITE ? 0 : 7;
  if (position.squares[kingHome] !== piece(side, KING)) return;
  if (isAttacked(position, kingHome, opponent(side))) return;
  const base = squareOf(0, rank);
  if (
    (position.castlingRights & kingRight) !== 0 &&
    position.squares[base + 5] === EMPTY &&
    position.squares[base + 6] === EMPTY &&
    !isAttacked(position, base + 5, opponent(side)) &&
    position.squares[base + 7] === piece(side, ROOK)
  ) {
    moves.push({ from: kingHome, to: base + 6, promotion: PROMOTION_NONE });
  }
  if (
    (position.castlingRights & queenRight) !== 0 &&
    position.squares[base + 1] === EMPTY &&
    position.squares[base + 2] === EMPTY &&
    position.squares[base + 3] === EMPTY &&
    !isAttacked(position, base + 3, opponent(side)) &&
    position.squares[base] === piece(side, ROOK)
  ) {
    moves.push({ from: kingHome, to: base + 2, promotion: PROMOTION_NONE });
  }
}

// ── applying a move ────────────────────────────────────────────────────────────────────────────────────────

/**
 * Apply a pseudo-legal move and return the position that results.
 *
 * Nothing here checks legality: the caller decides that by asking whether the mover's king is attacked afterwards.
 * A move the pieces do not allow is not rejected here either — that is {@link isPseudoLegal}'s answer, and it is
 * asked first.
 */
export function applyMove(position: Position, move: Move): Position {
  const squares = position.squares.slice();
  const moving = position.squares[move.from];
  const mover = colourOf(moving);
  const kind = kindOf(moving);
  const target = position.squares[move.to];

  squares[move.from] = EMPTY;
  squares[move.to] = move.promotion === PROMOTION_NONE ? moving : piece(mover, kindForPromotion(move.promotion));

  // En passant: a pawn that moves diagonally onto an empty square has taken the pawn beside it.
  const enPassant = kind === PAWN && target === EMPTY && fileOf(move.from) !== fileOf(move.to);
  if (enPassant) squares[squareOf(fileOf(move.to), rankOf(move.from))] = EMPTY;

  // Castling: the king's two-square move carries its rook.
  if (kind === KING) {
    const step = move.to - move.from;
    if (step === 2 || step === -2) {
      const rookFrom = step === 2 ? move.from + 3 : move.from - 4;
      const rookTo = step === 2 ? move.from + 1 : move.from - 1;
      squares[rookTo] = position.squares[rookFrom];
      squares[rookFrom] = EMPTY;
    }
  }

  const enPassantTarget =
    kind === PAWN && Math.abs(move.to - move.from) === 16 ? Math.trunc((move.from + move.to) / 2) : NO_SQUARE;

  return {
    squares,
    sideToMove: opponent(mover),
    castlingRights: position.castlingRights & castlingMask(position, move, kind),
    enPassant: enPassantTarget,
    halfmoveClock:
      kind === PAWN || target !== EMPTY || enPassant ? 0 : Math.min(position.halfmoveClock + 1, 0xffff),
    // The move number is capped where a FEN may carry it, so a position this module produces is always one it can
    // read back. A game cannot reach the cap inside the payload's own 1,300-ply ceiling; the cap is there so the
    // round trip stays true if a caller ever feeds a longer one in.
    fullmoveNumber: mover === BLACK ? Math.min(position.fullmoveNumber + 1, 10_000) : position.fullmoveNumber,
  };
}

/**
 * Which castling rights survive this move: the mover's own rights when the king moves at all or the rook leaves
 * its corner, and the opponent's right when a rook is captured in its corner.
 */
function castlingMask(position: Position, move: Move, kind: number): number {
  let mask = ALL_CASTLING_RIGHTS;
  if (kind === KING) {
    mask &= colourOf(position.squares[move.from]) === WHITE
      ? ALL_CASTLING_RIGHTS & ~(CASTLE_WHITE_KING | CASTLE_WHITE_QUEEN)
      : ALL_CASTLING_RIGHTS & ~(CASTLE_BLACK_KING | CASTLE_BLACK_QUEEN);
  }
  // A rook leaving or being taken on a corner square drops that corner's right, whichever colour is moving: the
  // right belongs to the *square*, not to the piece that happens to stand there now.
  const corners: ReadonlyArray<readonly [number, number]> = [
    [0, CASTLE_WHITE_QUEEN],
    [7, CASTLE_WHITE_KING],
    [56, CASTLE_BLACK_QUEEN],
    [63, CASTLE_BLACK_KING],
  ];
  for (const [square, right] of corners) {
    if ((move.from === square && kind === ROOK) || move.to === square) mask &= ~right;
  }
  return mask;
}

/** Whether applying `move` would leave the mover's own king attacked. */
export function leavesMoverInCheck(position: Position, move: Move): boolean {
  const mover = colourOf(position.squares[move.from]);
  const next = applyMove(position, move);
  const king = kingSquare(next, mover);
  // The mover's king was already gone, which the FEN parser refuses; treating it as "in check" fails closed.
  return king === null ? true : isAttacked(next, king, opponent(mover));
}

/**
 * Whether `move` is a move the pieces allow — the same answer {@link pseudoLegalMoves} gives, decided for one move
 * instead of all of them.
 *
 * Replaying a game needs this question once per ply and nothing else, and generating every move to answer it
 * costs the whole move list. The two agree exactly, which `chess-rules.test.ts` asks exhaustively for several
 * positions rather than assuming.
 */
export function isPseudoLegal(position: Position, move: Move): boolean {
  if (
    move.from < 0 ||
    move.from > 63 ||
    move.to < 0 ||
    move.to > 63 ||
    move.promotion < 0 ||
    move.promotion > 4 ||
    move.from === move.to
  ) {
    return false;
  }
  const moving = position.squares[move.from];
  if (moving === EMPTY || colourOf(moving) !== position.sideToMove) return false;
  const target = position.squares[move.to];
  if (target !== EMPTY && colourOf(target) === position.sideToMove) return false;
  switch (kindOf(moving)) {
    case PAWN:
      return pawnIsLegal(position, move);
    case KNIGHT:
      return move.promotion === PROMOTION_NONE && isStep(move, KNIGHT_STEPS);
    case BISHOP:
      return move.promotion === PROMOTION_NONE && isRay(position, move, BISHOP_DIRECTIONS);
    case ROOK:
      return move.promotion === PROMOTION_NONE && isRay(position, move, ROOK_DIRECTIONS);
    case QUEEN:
      return (
        move.promotion === PROMOTION_NONE &&
        (isRay(position, move, ROOK_DIRECTIONS) || isRay(position, move, BISHOP_DIRECTIONS))
      );
    case KING:
      return kingIsLegal(position, move);
    default:
      return false;
  }
}

function isStep(move: Move, steps: ReadonlyArray<readonly [number, number]>): boolean {
  const df = fileOf(move.to) - fileOf(move.from);
  const dr = rankOf(move.to) - rankOf(move.from);
  return steps.some(([dx, dy]) => dx === df && dy === dr);
}

/** Whether the move lies on one of `directions` and the squares strictly between the ends are empty. */
function isRay(
  position: Position,
  move: Move,
  directions: ReadonlyArray<readonly [number, number]>,
): boolean {
  const df = fileOf(move.to) - fileOf(move.from);
  const dr = rankOf(move.to) - rankOf(move.from);
  for (const [dx, dy] of directions) {
    // On the line: the cross product vanishes.
    if (df * dy !== dr * dx) continue;
    // And in its direction, not the opposite one.
    if ((df !== 0 && Math.sign(df) !== dx) || (dr !== 0 && Math.sign(dr) !== dy)) continue;
    let file = fileOf(move.from) + dx;
    let rank = rankOf(move.from) + dy;
    while (file !== fileOf(move.to) || rank !== rankOf(move.to)) {
      if (!inBounds(file, rank) || position.squares[squareOf(file, rank)] !== EMPTY) return false;
      file += dx;
      rank += dy;
    }
    return true;
  }
  return false;
}

function pawnIsLegal(position: Position, move: Move): boolean {
  const side = position.sideToMove;
  const forward = side === WHITE ? 1 : -1;
  const startRank = side === WHITE ? 1 : 6;
  const lastRank = side === WHITE ? 7 : 0;
  const fromFile = fileOf(move.from);
  const fromRank = rankOf(move.from);
  const toFile = fileOf(move.to);
  const toRank = rankOf(move.to);
  const target = position.squares[move.to];

  // A promotion is required exactly when the move lands on the last rank, and only there.
  if ((toRank === lastRank) !== (move.promotion !== PROMOTION_NONE)) return false;
  if (toFile === fromFile) {
    if (target !== EMPTY) return false;
    const step = toRank - fromRank;
    if (step === forward) return true;
    // The double push, which only exists from the pawn's own rank and through an empty square.
    return (
      step === forward * 2 &&
      fromRank === startRank &&
      position.squares[squareOf(fromFile, fromRank + forward)] === EMPTY
    );
  }
  if (Math.abs(toFile - fromFile) !== 1 || toRank - fromRank !== forward) return false;
  if (target !== EMPTY) return true; // the target was already known not to be our own piece
  // An empty destination on a diagonal is a capture only when it is the en passant target.
  return move.to === position.enPassant;
}

function kingIsLegal(position: Position, move: Move): boolean {
  if (move.promotion !== PROMOTION_NONE) return false;
  if (isStep(move, KING_STEPS)) return true;
  const side = position.sideToMove;
  const home = side === WHITE ? 4 : 60;
  const kingRight = side === WHITE ? CASTLE_WHITE_KING : CASTLE_BLACK_KING;
  const queenRight = side === WHITE ? CASTLE_WHITE_QUEEN : CASTLE_BLACK_QUEEN;
  const rank = side === WHITE ? 0 : 7;
  if (move.from !== home) return false;
  const base = squareOf(0, rank);
  if (move.to === base + 6) {
    return (
      (position.castlingRights & kingRight) !== 0 &&
      position.squares[base + 5] === EMPTY &&
      position.squares[base + 6] === EMPTY &&
      position.squares[base + 7] === piece(side, ROOK) &&
      !isAttacked(position, home, opponent(side)) &&
      !isAttacked(position, base + 5, opponent(side))
    );
  }
  if (move.to === base + 2) {
    return (
      (position.castlingRights & queenRight) !== 0 &&
      position.squares[base + 1] === EMPTY &&
      position.squares[base + 2] === EMPTY &&
      position.squares[base + 3] === EMPTY &&
      position.squares[base] === piece(side, ROOK) &&
      !isAttacked(position, home, opponent(side)) &&
      !isAttacked(position, base + 3, opponent(side))
    );
  }
  return false;
}

/** Every legal move for the side to move: pseudo-legal, and not leaving the mover's own king attacked. */
export function legalMoves(position: Position): Move[] {
  return pseudoLegalMoves(position).filter((move) => !leavesMoverInCheck(position, move));
}

/** The legal moves that start on `square` — what a board shows when a piece is selected. */
export function legalMovesFrom(position: Position, square: number): Move[] {
  return legalMoves(position).filter((move) => move.from === square);
}

/** Whether the side to move has any legal move at all — the question checkmate and stalemate are made of. */
export function hasLegalMove(position: Position): boolean {
  return legalMoves(position).length > 0;
}

/**
 * Whether the position is dead: no sequence of legal moves can produce mate, so the game is drawn whatever the *
 * players do.
 *
 * With no pawn, rook or queen anywhere, a position is dead when its only remaining force is bishops that all stand
 * on one colour of square, or a single knight. Everything else is not claimed as a draw, including two knights and
 * king-and-bishop against king-and-bishop on opposite colours: those can mate, so calling them dead would end
 * games that are not over.
 */
export function isInsufficientMaterial(position: Position): boolean {
  let knights = 0;
  let bishops = 0;
  let bishopColours = 0; // bit 0: a light-square bishop exists; bit 1: a dark-square one does
  let heavy = 0;
  for (let square = 0; square < 64; square += 1) {
    const pieceByte = position.squares[square];
    if (pieceByte === EMPTY) continue;
    switch (kindOf(pieceByte)) {
      case PAWN:
      case ROOK:
      case QUEEN:
        heavy += 1;
        break;
      case KNIGHT:
        knights += 1;
        break;
      case BISHOP: {
        bishops += 1;
        const light = (fileOf(square) + rankOf(square)) % 2 !== 0;
        bishopColours |= light ? 1 : 2;
        break;
      }
      default:
        break;
    }
  }
  if (heavy > 0) return false;
  if (knights === 0) return bitCount(bishopColours) <= 1;
  return bishops === 0 && knights === 1;
}

function bitCount(value: number): number {
  let bits = 0;
  let rest = value;
  while (rest !== 0) {
    bits += rest & 1;
    rest >>= 1;
  }
  return bits;
}

// ── FEN ────────────────────────────────────────────────────────────────────────────────────────────────────

/** The standard start, parsed through the same parser every supplied position goes through. */
export function standardPosition(): Position {
  const position = parseFen(START_FEN);
  // The standard position is one these rules accept; a null here would be a bug in the parser, not a bad input.
  if (position === null) throw new Error("the standard position no longer parses");
  return position;
}

/**
 * Parse the six-field FEN these rules support, or answer `null`.
 *
 * Every check is a refusal, never a repair: a position that cannot be reached legally, or that the rules cannot
 * express, must not be guessed at, because a guessed position would silently change what a move list means. This
 * is what makes a server-issued Random start safe to accept — either it is a position the referee would also read,
 * or the game does not start.
 */
export function parseFen(fen: string): Position | null {
  if (fen.length === 0 || fen.length > MAX_FEN_BYTES) return null;
  const fields = splitFields(fen);
  if (fields === null) return null;

  const squares = new Uint8Array(64);
  let rank = 7;
  let file = 0;
  for (const character of fields[0]) {
    if (character === "/") {
      if (file !== 8 || rank === 0) return null;
      rank -= 1;
      file = 0;
    } else if (character >= "1" && character <= "9") {
      file += character.charCodeAt(0) - 48;
      if (file > 8) return null;
    } else {
      const pieceByte = PIECE_BY_LETTER[character];
      if (pieceByte === undefined) return null;
      if (file >= 8 || rank < 0) return null;
      squares[squareOf(file, rank)] = pieceByte;
      file += 1;
    }
  }
  if (file !== 8 || rank !== 0) return null;

  const sideToMove = fields[1] === "w" ? WHITE : fields[1] === "b" ? BLACK : null;
  if (sideToMove === null) return null;

  let castlingRights = 0;
  if (fields[2] !== "-") {
    let previous = 0;
    for (const character of fields[2]) {
      const right = CASTLE_BY_LETTER[character];
      if (right === undefined) return null;
      if (right <= previous) return null; // out of order or repeated
      previous = right;
      castlingRights |= right;
    }
    if (
      (castlingRights & (CASTLE_WHITE_KING | CASTLE_WHITE_QUEEN)) !== 0 &&
      (squares[4] !== piece(WHITE, KING) ||
        ((castlingRights & CASTLE_WHITE_KING) !== 0 && squares[7] !== piece(WHITE, ROOK)) ||
        ((castlingRights & CASTLE_WHITE_QUEEN) !== 0 && squares[0] !== piece(WHITE, ROOK)))
    ) {
      return null;
    }
    if (
      (castlingRights & (CASTLE_BLACK_KING | CASTLE_BLACK_QUEEN)) !== 0 &&
      (squares[60] !== piece(BLACK, KING) ||
        ((castlingRights & CASTLE_BLACK_KING) !== 0 && squares[63] !== piece(BLACK, ROOK)) ||
        ((castlingRights & CASTLE_BLACK_QUEEN) !== 0 && squares[56] !== piece(BLACK, ROOK)))
    ) {
      return null;
    }
  }

  let enPassant = NO_SQUARE;
  if (fields[3] !== "-") {
    if (fields[3].length !== 2) return null;
    const epFile = fields[3].charCodeAt(0) - 97;
    const epRank = fields[3].charCodeAt(1) - 49;
    if (!inBounds(epFile, epRank)) return null;
    const target = squareOf(epFile, epRank);
    if (squares[target] !== EMPTY) return null;
    // White to move: black has just played a double push, so the target is on rank 6, the pawn that made it stands
    // on rank 5, and the square it left on rank 7 must now be empty. Black to move is the same picture three
    // ranks lower.
    const targetRank = sideToMove === WHITE ? 5 : 2;
    const pawnRank = sideToMove === WHITE ? 4 : 3;
    const originRank = sideToMove === WHITE ? 6 : 1;
    if (epRank !== targetRank) return null;
    if (squares[squareOf(epFile, pawnRank)] !== piece(opponent(sideToMove), PAWN)) return null;
    if (squares[squareOf(epFile, originRank)] !== EMPTY) return null;
    enPassant = target;
  }

  const halfmoveClock = parseNumber(fields[4], 0, 150);
  if (halfmoveClock === null) return null;
  const fullmoveNumber = parseNumber(fields[5], 1, 10_000);
  if (fullmoveNumber === null) return null;

  const position: Position = {
    squares,
    sideToMove,
    castlingRights,
    enPassant,
    halfmoveClock,
    fullmoveNumber,
  };

  // The position must be reachable: one king each, no impossible material, and the side that just moved must not
  // be left in check. This also refuses adjacent kings, which is the case that makes a legal move list meaningless.
  if (!legalMaterial(position)) return null;
  const justMoved = kingSquare(position, opponent(sideToMove));
  if (justMoved === null) return null;
  if (isAttacked(position, justMoved, sideToMove)) return null;
  return position;
}

const PIECE_BY_LETTER: Readonly<Record<string, number | undefined>> = {
  P: piece(WHITE, PAWN),
  N: piece(WHITE, KNIGHT),
  B: piece(WHITE, BISHOP),
  R: piece(WHITE, ROOK),
  Q: piece(WHITE, QUEEN),
  K: piece(WHITE, KING),
  p: piece(BLACK, PAWN),
  n: piece(BLACK, KNIGHT),
  b: piece(BLACK, BISHOP),
  r: piece(BLACK, ROOK),
  q: piece(BLACK, QUEEN),
  k: piece(BLACK, KING),
};

const PIECE_LETTERS: ReadonlyArray<string> = ["", "P", "N", "B", "R", "Q", "K"];

const CASTLE_BY_LETTER: Readonly<Record<string, number | undefined>> = {
  K: CASTLE_WHITE_KING,
  Q: CASTLE_WHITE_QUEEN,
  k: CASTLE_BLACK_KING,
  q: CASTLE_BLACK_QUEEN,
};

/** Six non-empty fields separated by single spaces: no leading, trailing or doubled space, exactly six. */
function splitFields(fen: string): string[] | null {
  const fields: string[] = [];
  let start = 0;
  for (let index = 0; index <= fen.length; index += 1) {
    if (index !== fen.length && fen.charCodeAt(index) !== 32) continue;
    if (fields.length === 6) return null; // a seventh field
    if (index === start) return null; // an empty field, i.e. a leading, trailing or doubled space
    fields.push(fen.slice(start, index));
    start = index + 1;
  }
  return fields.length === 6 ? fields : null;
}

function parseNumber(field: string, min: number, max: number): number | null {
  if (field.length === 0 || field.length > 5) return null;
  let value = 0;
  for (const character of field) {
    if (character < "0" || character > "9") return null;
    value = value * 10 + (character.charCodeAt(0) - 48);
    if (value > max) return null;
  }
  return value < min ? null : value;
}

function legalMaterial(position: Position): boolean {
  const pawns = [0, 0];
  const totals = [0, 0];
  const kings = [0, 0];
  for (let square = 0; square < 64; square += 1) {
    const pieceByte = position.squares[square];
    if (pieceByte === EMPTY) continue;
    const colour = colourOf(pieceByte);
    totals[colour] += 1;
    if (kindOf(pieceByte) === PAWN) {
      pawns[colour] += 1;
      // A pawn on the first or last rank cannot exist: it would have promoted.
      if (square < 8 || square >= 56) return false;
    } else if (kindOf(pieceByte) === KING) {
      kings[colour] += 1;
    }
  }
  return (
    kings[WHITE] === 1 &&
    kings[BLACK] === 1 &&
    totals[WHITE] <= 16 &&
    totals[BLACK] <= 16 &&
    pawns[WHITE] <= 8 &&
    pawns[BLACK] <= 8
  );
}

/**
 * The FEN of a position: the exact six fields {@link parseFen} reads back.
 *
 * Rank 8 is written first, so a position that came from a FEN returns the same string it was given — which is what
 * a replay needs, because every field that changes how the game is replayed has to survive the round trip, not just
 * the pieces.
 */
export function toFen(position: Position): string {
  let board = "";
  for (let rank = 7; rank >= 0; rank -= 1) {
    let empty = 0;
    for (let file = 0; file < 8; file += 1) {
      const pieceByte = position.squares[squareOf(file, rank)];
      if (pieceByte === EMPTY) {
        empty += 1;
        continue;
      }
      if (empty > 0) {
        board += String(empty);
        empty = 0;
      }
      const letter = PIECE_LETTERS[kindOf(pieceByte)];
      board += colourOf(pieceByte) === WHITE ? letter : letter.toLowerCase();
    }
    if (empty > 0) board += String(empty);
    if (rank > 0) board += "/";
  }

  let castling = "";
  if ((position.castlingRights & CASTLE_WHITE_KING) !== 0) castling += "K";
  if ((position.castlingRights & CASTLE_WHITE_QUEEN) !== 0) castling += "Q";
  if ((position.castlingRights & CASTLE_BLACK_KING) !== 0) castling += "k";
  if ((position.castlingRights & CASTLE_BLACK_QUEEN) !== 0) castling += "q";
  if (castling === "") castling = "-";

  const enPassant = position.enPassant === NO_SQUARE ? "-" : squareName(position.enPassant);
  const side = position.sideToMove === WHITE ? "w" : "b";
  return `${board} ${side} ${castling} ${enPassant} ${position.halfmoveClock} ${position.fullmoveNumber}`;
}

// ── adjudication ───────────────────────────────────────────────────────────────────────────────────────────

/** Plies since the last capture or pawn move at which the fifty-move rule draws. */
export const FIFTY_MOVE_PLIES = 100;
/**
 * The seventy-five-move rule. Unreachable while the fifty-move rule ends the game first, and implemented anyway so
 * the referee says what happens rather than what is convenient.
 */
export const SEVENTY_FIVE_MOVE_PLIES = 150;

/** Why a game is drawn. */
export type DrawReason =
  | "stalemate"
  | "insufficient-material"
  | "fivefold-repetition"
  | "seventy-five-move"
  | "threefold-repetition"
  | "fifty-move"
  | "agreement";

/** What a position makes the game. Read off the board, never off anyone's claim. */
export type GameOutcome =
  | { readonly kind: "ongoing" }
  | { readonly kind: "mate"; readonly winner: Colour }
  | { readonly kind: "draw"; readonly reason: DrawReason };

/** Options for {@link adjudicate}: the repetition history and whether the players agreed a draw. */
export interface AdjudicationOptions {
  /**
   * The keys of every position the game has stood in, the current one included — `ChessGame.keys`. Omitted or
   * short, repetition is under-reported rather than invented, which is the safe direction.
   */
  readonly keys?: readonly PositionKey[];
  /** The protocol's record of a draw by agreement. The only thing that authorises one. */
  readonly drawAgreed?: boolean;
}

/**
 * The result of a position, in the referee's fixed order. The first rule that matches decides.
 *
 * 1. checkmate, 2. stalemate, 3. insufficient material, 4. fivefold, 5. seventy-five moves, 6. threefold,
 * 7. fifty moves, 8. agreement, 9. still playing. Mate is answered before every draw so a flag or a clock cannot
 * overrule it, and a dead position is a draw whatever anyone agreed.
 */
export function adjudicate(position: Position, options: AdjudicationOptions = {}): GameOutcome {
  const inCheck = isInCheck(position);
  const anyMove = hasLegalMove(position);
  if (inCheck && !anyMove) return { kind: "mate", winner: opponent(position.sideToMove) };
  if (!inCheck && !anyMove) return { kind: "draw", reason: "stalemate" };
  if (isInsufficientMaterial(position)) return { kind: "draw", reason: "insufficient-material" };
  const repetitions = repetitionCount(position, options.keys);
  if (repetitions >= 5) return { kind: "draw", reason: "fivefold-repetition" };
  if (position.halfmoveClock >= SEVENTY_FIVE_MOVE_PLIES) {
    return { kind: "draw", reason: "seventy-five-move" };
  }
  if (repetitions >= 3) return { kind: "draw", reason: "threefold-repetition" };
  if (position.halfmoveClock >= FIFTY_MOVE_PLIES) return { kind: "draw", reason: "fifty-move" };
  if (options.drawAgreed === true) return { kind: "draw", reason: "agreement" };
  return { kind: "ongoing" };
}

function repetitionCount(position: Position, keys: readonly PositionKey[] | undefined): number {
  const key = positionKey(position);
  if (keys === undefined) return 1;
  let occurrences = 0;
  for (const candidate of keys) {
    if (candidate === key) occurrences += 1;
  }
  // The position in hand is itself one occurrence, even if the caller's history does not reach it.
  return Math.max(occurrences, 1);
}

// ── a game in progress ─────────────────────────────────────────────────────────────────────────────────────

/**
 * A game: where it started, the moves played, the position they reach, and the keys of every position on the way.
 *
 * The keys are what make repetition answerable while a game is being played, and they are carried explicitly
 * rather than kept in module state so two games can be on one page without counting each other's positions.
 */
export interface ChessGame {
  readonly start: Position;
  readonly moves: readonly Move[];
  readonly position: Position;
  readonly keys: readonly PositionKey[];
}

/** Start a game from a position — the standard one by default, or a server-issued Random start. */
export function newGame(start: Position = standardPosition()): ChessGame {
  return { start, moves: [], position: start, keys: [positionKey(start)] };
}

/**
 * Play a move, or answer `null` when the move is not legal in this position.
 *
 * `null` rather than an exception because the caller is a board: an illegal move is a click the player did not
 * mean, not a failure of the page.
 */
export function playMove(game: ChessGame, move: Move): ChessGame | null {
  if (!isPseudoLegal(game.position, move)) return null;
  if (leavesMoverInCheck(game.position, move)) return null;
  const position = applyMove(game.position, move);
  return {
    start: game.start,
    moves: [...game.moves, move],
    position,
    keys: [...game.keys, positionKey(position)],
  };
}

/** The result of the game as it stands. */
export function gameOutcome(game: ChessGame, options: { drawAgreed?: boolean } = {}): GameOutcome {
  return adjudicate(game.position, { keys: game.keys, drawAgreed: options.drawAgreed });
}

// ── the referee's verdict ─────────────────────────────────────────────────────────────────────────────────

/** The adapter ABI this frame format belongs to. A different ABI is a different number, never a reinterpretation. */
export const ABI_BYTE = 1;
/** The frame's header: `abi (1) || player (32) || u32le(payload length)`. */
export const FRAME_HEADER_BYTES = 1 + 32 + 4;
/** The ABI's fixed verdict length. */
export const VERDICT_BYTES = 38;
/** The payload's fixed header, up to and including the move count. */
const PAYLOAD_HEADER_BYTES = 15;
/** Payload version and game id this referee reads. */
const PAYLOAD_VERSION = 1;
const GAME_CHESS = 2;
/** The most moves a request may carry. */
const MAX_PAYLOAD_MOVES = 1_300;
/** Keeps the calendar arithmetic finite, as the service's payload parser does. */
const MAX_DAY = 3_650_000;
const FLAG_FEN_START = 1;
const FLAG_DRAW_AGREED = 2;
const CLAIM_DRAW = 3;

/** The refusal digest's domain. Unchanged from the module's first generation, so a refusal means one thing. */
export const REFUSAL_DOMAIN = "UltraChess/refused/v1";
/** The verdict digest's domain. A verdict and a refusal can never be confused: different tags. */
export const RESULT_DOMAIN = "UltraChess/result/v1";

/** The ABI's five outcomes. */
export type OutcomeCode = 0 | 1 | 2 | 3 | 4;
/** The request is not a game this referee can read. */
export const OUTCOME_INVALID: OutcomeCode = 0;
/** The player's side delivered mate. */
export const OUTCOME_WIN: OutcomeCode = 1;
/** The player's side was mated. */
export const OUTCOME_LOSS: OutcomeCode = 2;
/** A draw by any rule above. */
export const OUTCOME_TIE: OutcomeCode = 3;
/** The game has not finished. */
export const OUTCOME_CANCELLED: OutcomeCode = 4;

/** The outcome names the vectors use. */
export const OUTCOME_NAMES: Readonly<Record<OutcomeCode, string>> = {
  [OUTCOME_INVALID]: "invalid",
  [OUTCOME_WIN]: "win",
  [OUTCOME_LOSS]: "loss",
  [OUTCOME_TIE]: "tie",
  [OUTCOME_CANCELLED]: "cancelled",
};

/** What the referee answers: the outcome, the plies it replayed, and the digest that commits to both. */
export interface Verdict {
  readonly outcome: OutcomeCode;
  /** Plies replayed: the move count for a verdict, `0` for a refusal. */
  readonly score: number;
  readonly digest: Uint8Array;
  /** The ABI's 38 bytes: `abi || outcome || u32le(score) || digest`, in that order. */
  readonly bytes: Uint8Array;
}

/**
 * Adjudicate one ABI input frame, or refuse it.
 *
 * The frame is `abi (1) || player (32) || u32le(payload length) || payload`, and the payload is the `result/v1`
 * format of `docs/ULTRACHESS_REFEREE_SPEC_V1.md` §2. A frame this function cannot read, and a move list that is
 * not a game, both produce the refusal verdict — the same 38 bytes the guest writes when it says "not a game I can
 * read". Nothing is applied speculatively and no partial result is reported.
 */
export function judgeFrame(frame: Uint8Array): Verdict {
  const parsed = readFrame(frame);
  if (parsed === null) return refusal(frame);
  let position = parsed.start;
  const keys: PositionKey[] = [positionKey(position)];
  for (let ply = 0; ply < parsed.count; ply += 1) {
    const base = parsed.movesOffset + ply * 3;
    const move: Move = {
      from: frame[base],
      to: frame[base + 1],
      promotion: frame[base + 2] as Promotion,
    };
    if (!isPseudoLegal(position, move)) return refusal(frame);
    if (leavesMoverInCheck(position, move)) return refusal(frame);
    position = applyMove(position, move);
    keys.push(positionKey(position));
  }
  const outcome = outcomeCode(adjudicate(position, { keys, drawAgreed: parsed.drawAgreed }), parsed.playerSide);
  return buildVerdict(frame, outcome, parsed.count);
}

/** The refusal: the ABI's `invalid` outcome, worth nothing, committing to the exact bytes refused. */
function refusal(frame: Uint8Array): Verdict {
  const digest = sha3_256(concatBytes([encodeUtf8(REFUSAL_DOMAIN), frame]));
  return assembleVerdict(OUTCOME_INVALID, 0, digest);
}

function buildVerdict(frame: Uint8Array, outcome: OutcomeCode, score: number): Verdict {
  const digest = sha3_256(
    concatBytes([encodeUtf8(RESULT_DOMAIN), frame, Uint8Array.of(outcome), uint32le(score)]),
  );
  return assembleVerdict(outcome, score, digest);
}

function assembleVerdict(outcome: OutcomeCode, score: number, digest: Uint8Array): Verdict {
  const bytes = new Uint8Array(VERDICT_BYTES);
  bytes[0] = ABI_BYTE;
  bytes[1] = outcome;
  new DataView(bytes.buffer).setUint32(2, score, true);
  bytes.set(digest, 6);
  return { outcome, score, digest, bytes };
}

/** The outcome code for a board result, seen from the side the submitting address played. */
function outcomeCode(outcome: GameOutcome, playerSide: Colour): OutcomeCode {
  switch (outcome.kind) {
    case "ongoing":
      return OUTCOME_CANCELLED;
    case "draw":
      return OUTCOME_TIE;
    case "mate":
      return outcome.winner === playerSide ? OUTCOME_WIN : OUTCOME_LOSS;
  }
}

interface ParsedFrame {
  readonly start: Position;
  readonly movesOffset: number;
  readonly count: number;
  readonly playerSide: Colour;
  readonly drawAgreed: boolean;
}

/** The frame and payload's checks, in the order the referee makes them. Nothing is defaulted or repaired. */
function readFrame(frame: Uint8Array): ParsedFrame | null {
  if (frame.length < FRAME_HEADER_BYTES || frame[0] !== ABI_BYTE) return null;
  const view = new DataView(frame.buffer, frame.byteOffset, frame.byteLength);
  const declared = view.getUint32(33, true);
  if (declared !== frame.length - FRAME_HEADER_BYTES) return null;

  const payloadOffset = FRAME_HEADER_BYTES;
  const payloadLength = frame.length - payloadOffset;
  if (payloadLength < PAYLOAD_HEADER_BYTES) return null;
  const payload = new DataView(frame.buffer, frame.byteOffset + payloadOffset, payloadLength);

  if (frame[payloadOffset] !== PAYLOAD_VERSION || frame[payloadOffset + 1] !== GAME_CHESS) return null;
  if (payload.getUint32(2, true) === 0) return null;
  if (payload.getUint32(6, true) > MAX_DAY) return null;
  const playerSide = frame[payloadOffset + 10];
  if (playerSide !== WHITE && playerSide !== BLACK) return null;
  const flags = frame[payloadOffset + 11];
  if ((flags & ~(FLAG_FEN_START | FLAG_DRAW_AGREED)) !== 0) return null;
  const claimed = frame[payloadOffset + 12];
  if (claimed > CLAIM_DRAW) return null;
  // An agreement can only record a draw; any other claim alongside the flag contradicts itself.
  if ((flags & FLAG_DRAW_AGREED) !== 0 && claimed !== CLAIM_DRAW) return null;
  const count = payload.getUint16(13, true);
  if (count > MAX_PAYLOAD_MOVES) return null;

  let cursor = payloadOffset + PAYLOAD_HEADER_BYTES;
  let start: Position;
  if ((flags & FLAG_FEN_START) !== 0) {
    if (cursor >= frame.length) return null;
    const length = frame[cursor];
    cursor += 1;
    if (length === 0 || length > MAX_FEN_BYTES) return null;
    if (cursor + length > frame.length) return null;
    const fen = decodeAscii(frame, cursor, length);
    const parsed = parseFen(fen);
    if (parsed === null) return null;
    start = parsed;
    cursor += length;
  } else {
    start = standardPosition();
  }
  // Exactly the moves, and nothing after them: a trailing byte is a payload this referee did not read, and guessing
  // at it is how a format acquires two meanings.
  if (frame.length !== cursor + count * 3) return null;

  return { start, movesOffset: cursor, count, playerSide, drawAgreed: (flags & FLAG_DRAW_AGREED) !== 0 };
}

// ── byte helpers ──────────────────────────────────────────────────────────────────────────────────────────

/** Lowercase hex, the form every digest in this repository is written in. */
export function bytesToHex(bytes: Uint8Array): string {
  let hex = "";
  for (const byte of bytes) hex += byte.toString(16).padStart(2, "0");
  return hex;
}

function encodeUtf8(text: string): Uint8Array {
  return new TextEncoder().encode(text);
}

/** Latin-1 decoding: the FEN is ASCII, and anything above it fails the parser rather than being repaired. */
function decodeAscii(bytes: Uint8Array, offset: number, length: number): string {
  let text = "";
  for (let index = 0; index < length; index += 1) text += String.fromCharCode(bytes[offset + index]);
  return text;
}

function uint32le(value: number): Uint8Array {
  const bytes = new Uint8Array(4);
  new DataView(bytes.buffer).setUint32(0, value, true);
  return bytes;
}

function concatBytes(parts: readonly Uint8Array[]): Uint8Array {
  let total = 0;
  for (const part of parts) total += part.length;
  const joined = new Uint8Array(total);
  let offset = 0;
  for (const part of parts) {
    joined.set(part, offset);
    offset += part.length;
  }
  return joined;
}
