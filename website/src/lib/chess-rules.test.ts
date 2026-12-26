import { sha3_256 } from "@noble/hashes/sha3.js";
import { describe, expect, it } from "vitest";
import chessVectors from "@/lib/chess-vectors.generated.json";
import {
  adjudicate,
  antiOutcome,
  applyMove,
  BISHOP,
  BLACK,
  bytesToHex,
  captureWasMissed,
  CASTLE_WHITE_KING,
  deadAnti,
  EMPTY,
  gameOutcome,
  hasLegalMove,
  isInCheck,
  isInsufficientMaterial,
  isPseudoLegal,
  judgeFrame,
  kindForPromotion,
  legalMoves,
  legalMovesFrom,
  KING,
  newGame,
  NO_SQUARE,
  OUTCOME_CANCELLED,
  OUTCOME_INVALID,
  OUTCOME_NAMES,
  PAWN,
  pieceCount,
  parseFen,
  parseSquare,
  piece,
  playMove,
  positionKey,
  PROMOTION_CODES,
  PROMOTION_QUEEN,
  pseudoLegalMoves,
  QUEEN,
  REFUSAL_DOMAIN,
  RESULT_DOMAIN,
  ROOK,
  START_FEN,
  standardPosition,
  toFen,
  VARIANT_ANTI,
  VARIANT_CLASSIC,
  WHITE,
  type Move,
  type Position,
  type Promotion,
} from "@/lib/chess-rules";

/**
 * The rules are only worth having if they agree with the module that judges the result. The 24 vectors below are
 * the contract: each is an ABI frame and the exact 38 bytes the shipped referee answers it with, pinned by
 * `scripts/chess-vectors.py` from `python-chess` and replayed through the module. A disagreement here is a game the
 * browser would show finished and the service would refuse.
 */

interface Vector {
  readonly name: string;
  readonly note: string;
  readonly outcome: number;
  readonly outcomeName: string;
  readonly input: string;
  readonly expected: string;
}

const vectors: readonly Vector[] = chessVectors.vectors;

function bytesFromHex(hex: string): Uint8Array {
  const bytes = new Uint8Array(hex.length / 2);
  for (let index = 0; index < bytes.length; index += 1) {
    bytes[index] = Number.parseInt(hex.slice(index * 2, index * 2 + 2), 16);
  }
  return bytes;
}

function littleEndianUint32(value: number): Uint8Array {
  const bytes = new Uint8Array(4);
  new DataView(bytes.buffer).setUint32(0, value, true);
  return bytes;
}

function concat(parts: readonly Uint8Array[]): Uint8Array {
  const total = parts.reduce((sum, part) => sum + part.length, 0);
  const joined = new Uint8Array(total);
  let offset = 0;
  for (const part of parts) {
    joined.set(part, offset);
    offset += part.length;
  }
  return joined;
}

function square(name: string): number {
  const index = parseSquare(name);
  if (index === null) throw new Error(`\`${name}\` is not a square`);
  return index;
}

function move(from: string, to: string): Move {
  return { from: square(from), to: square(to), promotion: 0 };
}

function requireFen(fen: string): Position {
  const position = parseFen(fen);
  if (position === null) throw new Error(`\`${fen}\` should parse`);
  return position;
}

function moveKey(candidate: Move): string {
  return `${candidate.from}:${candidate.to}:${candidate.promotion}`;
}

function perft(position: Position, depth: number): number {
  if (depth === 0) return 1;
  let nodes = 0;
  for (const candidate of legalMoves(position)) {
    nodes += depth === 1 ? 1 : perft(applyMove(position, candidate), depth - 1);
  }
  return nodes;
}

describe("the referee's generated vectors", () => {
  it("carries all 24, so a fixture that moved fails here rather than passing quietly", () => {
    expect(vectors).toHaveLength(24);
    expect(new Set(vectors.map((vector) => vector.name)).size).toBe(24);
    for (const vector of vectors) {
      expect(bytesFromHex(vector.expected)).toHaveLength(38);
    }
  });

  for (const vector of vectors) {
    it(`${vector.name} replays to its pinned 38 bytes`, () => {
      const frame = bytesFromHex(vector.input);
      expect(frame.length).toBeGreaterThanOrEqual(37);
      expect(new DataView(frame.buffer, frame.byteOffset, frame.byteLength).getUint32(33, true)).toBe(
        frame.length - 37,
      );

      const before = Array.from(frame);
      const verdict = judgeFrame(frame);

      expect(bytesToHex(verdict.bytes)).toBe(vector.expected);
      expect(verdict.outcome).toBe(vector.outcome);
      expect(OUTCOME_NAMES[verdict.outcome]).toBe(vector.outcomeName);
      expect(verdict.score).toBe(
        new DataView(bytesFromHex(vector.expected).buffer).getUint32(2, true),
      );
      // A verdict is about the request, so it may not consume it.
      expect(Array.from(frame)).toEqual(before);
    });
  }

  it("keeps the nineteen v1 vectors byte for byte", () => {
    const v1 = vectors.filter((vector) => bytesFromHex(vector.input)[37] === 1);
    expect(v1).toHaveLength(19);
    for (const vector of v1) {
      const verdict = judgeFrame(bytesFromHex(vector.input));
      expect(bytesToHex(verdict.bytes)).toBe(vector.expected);
      // The bytes are the proof; the reason must be present exactly when it is a refusal, which is v1's own
      // distinction and not something v2 introduced.
      if (verdict.outcome === OUTCOME_INVALID) expect(verdict.reason).toBeDefined();
      else expect(verdict.reason).toBeUndefined();
    }
  });

  /**
   * The three anti vectors that must be *judged*. This is the half of the proof that a port refusing every v2 frame
   * cannot pass: each compares the 38 bytes against the bytes the independent reference wrote, so a refusal — which
   * would be 38 different bytes — fails here rather than passing.
   */
  it("judges the three decided anti vectors instead of refusing them", () => {
    for (const name of ["anti/legal-move", "anti/capture-taken", "anti/threefold"]) {
      const vector = vectors.find((candidate) => candidate.name === name);
      if (vector === undefined) throw new Error(`\`${name}\` is missing`);
      const verdict = judgeFrame(bytesFromHex(vector.input));
      expect(verdict.outcome).not.toBe(OUTCOME_INVALID);
      expect(verdict.reason).toBeUndefined();
      expect(bytesToHex(verdict.bytes)).toBe(vector.expected);
    }
  });

  /**
   * The other half, and the one that separates "read the payload" from "refused it": both refused anti vectors are
   * refusals, so their bytes match a refusal either way. Only the reason can tell a port that played the move list
   * from a port that never read it.
   */
  it("refuses an ignored capture by naming the compulsory capture", () => {
    const vector = vectors.find((candidate) => candidate.name === "anti/mandatory-capture-refused");
    if (vector === undefined) throw new Error("the anti capture vector is missing");
    const verdict = judgeFrame(bytesFromHex(vector.input));
    expect(verdict.outcome).toBe(OUTCOME_INVALID);
    expect(bytesToHex(verdict.bytes)).toBe(vector.expected);
    expect(verdict.reason).toBe("a capture that exists was not taken");
  });

  it("refuses a king's two-square move by naming the move", () => {
    const vector = vectors.find((candidate) => candidate.name === "anti/castling-refused");
    if (vector === undefined) throw new Error("the anti castling vector is missing");
    const verdict = judgeFrame(bytesFromHex(vector.input));
    expect(verdict.outcome).toBe(OUTCOME_INVALID);
    expect(bytesToHex(verdict.bytes)).toBe(vector.expected);
    expect(verdict.reason).toBe("a move the pieces do not allow");
  });

  it("commits to a verdict with the result domain and a refusal with the refusal domain", () => {
    // Rebuilt here from the documented recipes rather than read back from the module, so the two could disagree.
    const unfinished = vectors.find((vector) => vector.name === "unfinished/two-plies");
    if (unfinished === undefined) throw new Error("the unfinished vector is missing");
    const frame = bytesFromHex(unfinished.input);
    const verdict = judgeFrame(frame);
    const expectedDigest = sha3_256(
      concat([
        new TextEncoder().encode(RESULT_DOMAIN),
        frame,
        Uint8Array.of(OUTCOME_CANCELLED),
        littleEndianUint32(verdict.score),
      ]),
    );
    expect(bytesToHex(verdict.digest)).toBe(bytesToHex(expectedDigest));
    expect(verdict.digest).toHaveLength(32);

    const refused = frame.slice();
    refused[0] = 9; // not this ABI
    const refusal = judgeFrame(refused);
    expect(refusal.outcome).toBe(OUTCOME_INVALID);
    expect(refusal.score).toBe(0);
    expect(bytesToHex(refusal.digest)).toBe(
      bytesToHex(sha3_256(concat([new TextEncoder().encode(REFUSAL_DOMAIN), refused]))),
    );
  });
});

describe("a frame the referee cannot read", () => {
  const base = bytesFromHex(vectors[0].input);

  it("is refused by a verdict, not by throwing", () => {
    expect(judgeFrame(new Uint8Array()).outcome).toBe(OUTCOME_INVALID);
    expect(judgeFrame(new Uint8Array(36)).outcome).toBe(OUTCOME_INVALID);
    expect(judgeFrame(new Uint8Array(37).fill(0)).outcome).toBe(OUTCOME_INVALID);
  });

  it("is refused when the declared length is not the payload it carries", () => {
    const frame = base.slice();
    frame[33] += 1;
    const verdict = judgeFrame(frame);
    expect(verdict.outcome).toBe(OUTCOME_INVALID);
    expect(verdict.score).toBe(0);
  });

  it("is refused when the payload is longer than the moves it declares", () => {
    const frame = new Uint8Array(base.length + 1);
    frame.set(base);
    new DataView(frame.buffer).setUint32(33, base.length - 37 + 1, true);
    expect(judgeFrame(frame).outcome).toBe(OUTCOME_INVALID);
  });

  it("is refused when the payload's own fields contradict each other", () => {
    // The agreement flag may only accompany a claimed draw, and an unknown flag bit is not a flag.
    const payload = 37;
    const agreedWithoutClaim = base.slice();
    agreedWithoutClaim[payload + 11] = 2; // DRAW_AGREED, claimed still 0
    expect(judgeFrame(agreedWithoutClaim).outcome).toBe(OUTCOME_INVALID);

    const unknownFlag = base.slice();
    unknownFlag[payload + 11] = 0x80;
    expect(judgeFrame(unknownFlag).outcome).toBe(OUTCOME_INVALID);

    const zeroChain = base.slice();
    zeroChain.fill(0, payload + 2, payload + 6);
    expect(judgeFrame(zeroChain).outcome).toBe(OUTCOME_INVALID);

    const badSide = base.slice();
    badSide[payload + 10] = 2;
    expect(judgeFrame(badSide).outcome).toBe(OUTCOME_INVALID);

    const badClaim = base.slice();
    badClaim[payload + 12] = 4;
    expect(judgeFrame(badClaim).outcome).toBe(OUTCOME_INVALID);
  });

  it("is refused when a move in it is not legal", () => {
    // The pinned-knight vector: the knight is pinned and every move leaves the king in check.
    const pinned = vectors.find((vector) => vector.name === "illegal/pinned-knight");
    if (pinned === undefined) throw new Error("the pinned-knight vector is missing");
    expect(judgeFrame(bytesFromHex(pinned.input)).outcome).toBe(OUTCOME_INVALID);
  });
});

describe("move generation", () => {
  it("counts the standard position the way every engine does", () => {
    const start = standardPosition();
    expect(legalMoves(start)).toHaveLength(20);
    expect(perft(start, 2)).toBe(400);
    expect(perft(start, 3)).toBe(8_902);
  });

  it("counts Kiwipete, which is the position castling and pin bugs die in", () => {
    const kiwipete = requireFen("r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1");
    expect(legalMoves(kiwipete)).toHaveLength(48);
    expect(perft(kiwipete, 2)).toBe(2_039);
  });

  it("counts a position three plies from the start, where en passant and promotions race", () => {
    const third = requireFen("8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1");
    expect(perft(third, 1)).toBe(14);
    expect(perft(third, 2)).toBe(191);
  });

  it("decides one move exactly as the generator does, for every triple the payload can carry", () => {
    const positions = [
      START_FEN,
      "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
      "4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1",
      "4k3/P7/8/8/8/8/8/4K3 w - - 0 1",
      "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1",
      "rnb1kbnr/pppp1ppp/8/4p3/6Pq/5P2/PPPPP2P/RNBQKBNR w KQkq - 1 3",
    ];
    const mismatches: string[] = [];
    for (const fen of positions) {
      const position = requireFen(fen);
      const generated = new Set(pseudoLegalMoves(position).map(moveKey));
      for (let from = 0; from < 64; from += 1) {
        for (let to = 0; to < 64; to += 1) {
          for (let promotion = 0; promotion <= 4; promotion += 1) {
            const candidate: Move = { from, to, promotion: promotion as Promotion };
            if (isPseudoLegal(position, candidate) !== generated.has(moveKey(candidate))) {
              mismatches.push(`${fen}: ${from}->${to}/${promotion}`);
            }
          }
        }
      }
    }
    expect(mismatches).toEqual([]);
  });

  it("leaves a pinned piece where it is and lets the king step aside", () => {
    const pinned = requireFen("4r2k/8/8/8/8/8/4N3/4K3 w - - 0 1");
    const moves = legalMoves(pinned);
    expect(moves.some((candidate) => candidate.from === square("e2"))).toBe(false);
    expect(moves).toHaveLength(4);
    for (const target of ["d1", "f1", "d2", "f2"]) {
      expect(moves).toContainEqual({ from: square("e1"), to: square(target), promotion: 0 });
    }
  });
});

describe("castling", () => {
  const both = requireFen("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1");

  it("generates both sides when every condition holds, and carries the rook", () => {
    const moves = legalMoves(both);
    expect(moves).toContainEqual({ from: square("e1"), to: square("g1"), promotion: 0 });
    expect(moves).toContainEqual({ from: square("e1"), to: square("c1"), promotion: 0 });

    const short = applyMove(both, { from: square("e1"), to: square("g1"), promotion: 0 });
    expect(short.squares[square("g1")]).toBe(piece(WHITE, 6));
    expect(short.squares[square("f1")]).toBe(piece(WHITE, ROOK));
    expect(short.squares[square("h1")]).toBe(EMPTY);
    expect(short.castlingRights & CASTLE_WHITE_KING).toBe(0);

    const long = applyMove(both, { from: square("e1"), to: square("c1"), promotion: 0 });
    expect(long.squares[square("c1")]).toBe(piece(WHITE, 6));
    expect(long.squares[square("d1")]).toBe(piece(WHITE, ROOK));
    expect(long.squares[square("a1")]).toBe(EMPTY);
  });

  it("is gone once the rook has moved, even if it comes back", () => {
    const moved = applyMove(both, move("h1", "f1"));
    expect(moved.castlingRights & CASTLE_WHITE_KING).toBe(0);
    expect(applyMove(moved, move("f1", "h1")).castlingRights & CASTLE_WHITE_KING).toBe(0);
  });

  it("is refused out of, through and into check — each one separately", () => {
    const outOfCheck = requireFen("r3k2r/8/8/8/8/8/4r3/R3K2R w KQkq - 0 1");
    expect(legalMoves(outOfCheck)).not.toContainEqual({ from: square("e1"), to: square("g1"), promotion: 0 });
    expect(legalMoves(outOfCheck)).not.toContainEqual({ from: square("e1"), to: square("c1"), promotion: 0 });

    const throughCheck = requireFen("r3k2r/8/8/8/8/8/5r2/R3K2R w KQkq - 0 1");
    expect(legalMoves(throughCheck)).not.toContainEqual({ from: square("e1"), to: square("g1"), promotion: 0 });

    const intoCheck = requireFen("r3k2r/8/8/8/8/8/6r1/R3K2R w KQkq - 0 1");
    expect(legalMoves(intoCheck)).not.toContainEqual({ from: square("e1"), to: square("g1"), promotion: 0 });
  });

  it("is not generated at all from a Random start, whose FEN carries no rights", () => {
    const random = requireFen("1nbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w - - 0 1");
    expect(random.castlingRights).toBe(0);
    expect(toFen(random)).toBe("1nbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w - - 0 1");
    expect(legalMoves(random).some((candidate) => Math.abs(candidate.to - candidate.from) === 2)).toBe(false);
  });
});

describe("en passant", () => {
  const withTarget = requireFen("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1");

  it("captures the pawn beside the destination, not on it", () => {
    expect(legalMovesFrom(withTarget, square("e5"))).toContainEqual({
      from: square("e5"),
      to: square("d6"),
      promotion: 0,
    });
    const after = applyMove(withTarget, move("e5", "d6"));
    expect(after.squares[square("d5")]).toBe(EMPTY);
    expect(after.squares[square("d6")]).toBe(piece(WHITE, PAWN));
    expect(after.enPassant).toBe(NO_SQUARE);
    expect(after.halfmoveClock).toBe(0);
  });

  it("is an ordinary diagonal move onto an empty square without the target, so not a move", () => {
    const plain = requireFen("4k3/8/8/3pP3/8/8/8/4K3 w - - 0 1");
    expect(legalMovesFrom(plain, square("e5"))).not.toContainEqual({
      from: square("e5"),
      to: square("d6"),
      promotion: 0,
    });
  });
});

describe("promotion", () => {
  const promoting = requireFen("4k3/P7/8/8/8/8/8/4K3 w - - 0 1");

  it("offers exactly the four pieces the payload numbers, and nothing unnamed", () => {
    const moves = legalMovesFrom(promoting, square("a7"));
    expect([...moves].map((candidate) => candidate.promotion).sort()).toEqual([1, 2, 3, 4]);
    expect(moves).toHaveLength(4);
  });

  it("puts the named piece on the last rank", () => {
    for (const code of PROMOTION_CODES) {
      const after = applyMove(promoting, { from: square("a7"), to: square("a8"), promotion: code });
      expect(after.squares[square("a8")]).toBe(piece(WHITE, kindForPromotion(code)));
    }
    expect(applyMove(promoting, { from: square("a7"), to: square("a8"), promotion: PROMOTION_QUEEN }).squares[
      square("a8")
    ]).toBe(piece(WHITE, QUEEN));
  });

  it("rejects a code on an ordinary move and a last-rank move that names none", () => {
    expect(isPseudoLegal(standardPosition(), { from: square("e2"), to: square("e4"), promotion: 1 })).toBe(false);
    expect(isPseudoLegal(promoting, { from: square("a7"), to: square("a8"), promotion: 0 })).toBe(false);
    expect(isPseudoLegal(promoting, { from: square("a7"), to: square("a8"), promotion: 5 as Promotion })).toBe(
      false,
    );
  });
});

describe("what a position makes the game", () => {
  it("distinguishes mate from stalemate, which is the difference between a king in check and not", () => {
    const mated = requireFen("rnb1kbnr/pppp1ppp/8/4p3/6Pq/5P2/PPPPP2P/RNBQKBNR w KQkq - 1 3");
    expect(isInCheck(mated)).toBe(true);
    expect(hasLegalMove(mated)).toBe(false);
    expect(adjudicate(mated)).toEqual({ kind: "mate", winner: BLACK });

    const stalemated = requireFen("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1");
    expect(isInCheck(stalemated)).toBe(false);
    expect(hasLegalMove(stalemated)).toBe(false);
    expect(adjudicate(stalemated)).toEqual({ kind: "draw", reason: "stalemate" });

    const checked = requireFen("R6k/8/6K1/8/8/8/8/8 b - - 0 1");
    expect(isInCheck(checked)).toBe(true);
    expect(adjudicate(checked)).toEqual({ kind: "mate", winner: WHITE });
  });

  it("calls the positions the reference calls dead", () => {
    for (const [fen, dead] of [
      ["4k3/8/8/8/8/8/8/4K3 w - - 0 1", true], // bare kings
      ["4k3/8/8/8/8/8/8/3BK3 w - - 0 1", true], // king and bishop
      ["4k3/8/8/8/8/8/8/3NK3 w - - 0 1", true], // king and knight
      ["4k3/8/8/8/8/8/8/1B1B1K2 w - - 0 1", true], // two bishops, one colour of square
      ["4k1b1/8/8/8/8/8/8/3BK3 w - - 0 1", true], // d1 and g8 are both light
      ["4k3/8/8/8/8/8/8/1B1N1K2 w - - 0 1", false], // a bishop and a knight can mate
      ["3bk3/8/8/8/8/8/8/3BK3 w - - 0 1", false], // opposite colours
      ["4k3/8/8/8/8/8/8/3NNK2 w - - 0 1", false], // two knights
      ["4k3/8/8/8/8/8/4P3/4K3 w - - 0 1", false], // a pawn is enough
      ["4k3/8/8/8/8/8/8/3RK3 w - - 0 1", false], // and so is a rook
    ] as const) {
      expect(isInsufficientMaterial(requireFen(fen)), fen).toBe(dead);
    }
  });

  it("draws on the hundredth quiet ply, and still calls a mate on that ply a win", () => {
    const nearlyFifty = requireFen("4k3/8/8/8/8/8/8/R3K3 w - - 99 1");
    const drawn = applyMove(nearlyFifty, move("a1", "b1"));
    expect(drawn.halfmoveClock).toBe(100);
    expect(adjudicate(drawn)).toEqual({ kind: "draw", reason: "fifty-move" });

    const mating = requireFen("6k1/5ppp/8/8/8/8/8/R5K1 w - - 99 1");
    const won = applyMove(mating, move("a1", "a8"));
    expect(won.halfmoveClock).toBe(100);
    expect(adjudicate(won)).toEqual({ kind: "mate", winner: WHITE });

    const early = requireFen("4k3/8/8/8/8/8/8/R3K3 w - - 60 1");
    expect(adjudicate(applyMove(early, move("a1", "b1")))).toEqual({ kind: "ongoing" });
  });

  it("counts repetition against the final position, not against a position passed through", () => {
    const start = standardPosition();
    const shuffle = [
      move("g1", "f3"),
      move("g8", "f6"),
      move("f3", "g1"),
      move("f6", "g8"),
    ];
    let game = newGame(start);
    for (let round = 0; round < 2; round += 1) {
      for (const candidate of shuffle) {
        const next = playMove(game, candidate);
        if (next === null) throw new Error(`the shuffle broke on ${moveKey(candidate)}`);
        game = next;
      }
      // The start position has occurred twice at four plies and three times at eight, and only the second draws.
      expect(gameOutcome(game)).toEqual(
        round === 0 ? { kind: "ongoing" } : { kind: "draw", reason: "threefold-repetition" },
      );
    }
    expect(game.keys).toHaveLength(9);
    expect(game.keys[0]).toBe(positionKey(start));
    expect(game.keys[8]).toBe(positionKey(start));
  });

  it("takes an agreed draw only from the option, and never over a mate", () => {
    const quiet = requireFen("4k3/8/8/8/8/8/8/R3K3 w - - 0 1");
    expect(adjudicate(quiet)).toEqual({ kind: "ongoing" });
    expect(adjudicate(quiet, { drawAgreed: true })).toEqual({ kind: "draw", reason: "agreement" });

    const mated = requireFen("rnb1kbnr/pppp1ppp/8/4p3/6Pq/5P2/PPPPP2P/RNBQKBNR w KQkq - 1 3");
    expect(adjudicate(mated, { drawAgreed: true })).toEqual({ kind: "mate", winner: BLACK });
  });
});

describe("FEN", () => {
  it("round-trips every field it reads, so a replay carries the position rather than the pieces", () => {
    for (const fen of [
      START_FEN,
      "4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1",
      "1nbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w - - 0 1",
      "r3k2r/8/8/8/8/8/8/R3K2R b KQkq - 12 34",
      "4k3/8/8/8/8/8/8/4K2R w K - 7 9",
    ]) {
      expect(toFen(requireFen(fen))).toBe(fen);
    }
    expect(toFen(standardPosition())).toBe(START_FEN);
  });

  it("refuses what it cannot represent instead of repairing it", () => {
    for (const fen of [
      "",
      "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0", // five fields
      "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1 x", // seven fields
      "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBN w KQkq - 0 1", // seven files in a rank
      "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR x KQkq - 0 1", // not w or b
      "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w QK - 0 1", // castling out of order
      "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq e6 0 1", // no pawn to have doubled
      "8/8/8/8/8/8/8/8 w - - 0 1", // no kings
      "4k3/8/8/8/8/8/8/4K3 w - - 151 1", // clock past the supported range
      "4k3/8/8/8/8/8/8/4K3 w - - 0 0", // fullmove below one
      "4k3/8/8/8/8/8/8/P3K3 w - - 0 1", // a pawn on the first rank
      "3kK3/8/8/8/8/8/8/8 w - - 0 1", // kings adjacent: black is in check
      "4k3/8/8/8/8/8/8/4K3 w K - 0 1", // a right with no rook to use it
      " rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1", // a leading space
      "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR  w KQkq - 0 1", // a doubled space
    ]) {
      expect(parseFen(fen), `\`${fen}\` should be refused`).toBeNull();
    }
    // And what is supported parses, so the refusals above are not simply a parser that rejects everything.
    expect(parseFen(START_FEN)).not.toBeNull();
    expect(parseFen("4k3/8/8/8/8/8/8/4K3 b - - 0 1")).not.toBeNull();
    expect(parseFen("4k3/8/8/8/8/8/8/4K2R w K - 0 1")).not.toBeNull();
  });
});

describe("playing a game", () => {
  it("refuses a move the pieces do not allow without changing the game", () => {
    const game = newGame();
    expect(playMove(game, move("e2", "e5"))).toBeNull();
    expect(playMove(game, move("e7", "e5"))).toBeNull();
    expect(playMove(game, { from: square("e2"), to: square("e4"), promotion: 1 })).toBeNull();
    expect(game.moves).toHaveLength(0);

    const played = playMove(game, move("e2", "e4"));
    if (played === null) throw new Error("e2e4 is a legal first move");
    expect(played.position.sideToMove).toBe(BLACK);
    expect(played.position.enPassant).toBe(square("e3"));
    expect(played.position.fullmoveNumber).toBe(1);
    // The move number is bookkeeping, but a replay that has to re-spell its position must not lose it.
    expect(playMove(played, move("e7", "e5"))?.position.fullmoveNumber).toBe(2);
  });

  it("starts from the position it was given, so a Random game is just a game", () => {
    const random = requireFen("1nbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w - - 0 1");
    const game = newGame(random);
    expect(game.start).toBe(random);
    expect(toFen(game.position)).toBe(toFen(random));
    expect(gameOutcome(game)).toEqual({ kind: "ongoing" });
  });
});

/**
 * Anti-Chess's own rules, asked where a vector cannot go.
 *
 * Five vectors do reach this ruleset and they are the contract. But a vector may only begin at the standard position
 * — `result/v2` refuses a start in an anti payload — so every case that needs a hand-built board has to be asked
 * here, and asked directly.
 */
describe("Anti-Chess rules", () => {
  function antiFen(fen: string): Position {
    const position = parseFen(fen, VARIANT_ANTI);
    if (position === null) throw new Error(`\`${fen}\` should parse under Anti-Chess`);
    return position;
  }

  /** The standard start under Anti-Chess: same pieces, no castling rights. */
  function antiStart(): Position {
    return antiFen(START_FEN);
  }

  /** A board put together by hand, which is the only way to reach a position no legal game has produced yet. */
  function board(
    place: ReadonlyArray<readonly [string, number]>,
    side: typeof WHITE | typeof BLACK,
  ): Position {
    const squares = new Uint8Array(64);
    for (const [name, pieceByte] of place) squares[square(name)] = pieceByte;
    return { ...antiStart(), squares, sideToMove: side, enPassant: NO_SQUARE, halfmoveClock: 0 };
  }

  it("drops the castling rights the FEN spelled out, because the game has no castling", () => {
    expect(antiStart().castlingRights).toBe(0);
    expect(standardPosition().castlingRights).not.toBe(0);
  });

  it("carries no castling rights in the repetition key", () => {
    // A right nothing can exercise must not make two identical positions look different.
    expect(positionKey({ ...antiStart(), castlingRights: 15 })).toBe(positionKey(antiStart()));
  });

  it("offers five promotions, the fifth a king", () => {
    const position = antiFen("4k3/P7/8/8/8/8/8/4K3 w - - 0 1");
    const codes = legalMovesFrom(position, square("a7")).map((candidate) => candidate.promotion);
    expect(codes).toHaveLength(5);
    expect(codes).toContain(5);
  });

  it("puts the named king on the last rank", () => {
    const position = antiFen("4k3/P7/8/8/8/8/8/4K3 w - - 0 1");
    const promoted = applyMove(position, { from: square("a7"), to: square("a8"), promotion: 5 });
    expect(promoted.squares[square("a8")]).toBe(piece(WHITE, KING));
  });

  it("does not offer the fifth code in Classic", () => {
    const position = requireFen("4k3/P7/8/8/8/8/8/4K3 w - - 0 1");
    expect(isPseudoLegal(position, { from: square("a7"), to: square("a8"), promotion: 5 })).toBe(false);
    expect(position.variant).toBe(VARIANT_CLASSIC);
  });

  it("lets a pinned piece move, because there is no check to be in", () => {
    const fen = "4r2k/8/8/8/8/8/4N3/4K3 w - - 0 1";
    expect(legalMovesFrom(requireFen(fen), square("e2"))).toHaveLength(0);
    // All six knight moves, because none of them can leave a king "in check" in a game that has no check.
    expect(legalMovesFrom(antiFen(fen), square("e2"))).toHaveLength(6);
    expect(isInCheck(antiFen(fen))).toBe(false);
  });

  it("wants a capture that exists, and is satisfied when that capture is taken", () => {
    // After 1. e4 d5 the pawn on e4 can take, so a knight move is not a move in this game.
    const position = antiFen("rnbqkbnr/ppp1pppp/8/3p4/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2");
    expect(captureWasMissed(position, { from: square("g1"), to: square("f3"), promotion: 0 })).toBe(true);
    expect(captureWasMissed(position, { from: square("e4"), to: square("d5"), promotion: 0 })).toBe(false);
  });

  it("has won by losing every piece", () => {
    const position = board([["e8", piece(BLACK, KING)]], WHITE);
    expect(pieceCount(position, WHITE)).toBe(0);
    expect(antiOutcome(position)).toEqual({
      kind: "anti-win",
      winner: WHITE,
      reason: "the-loser-has-no-pieces",
    });
  });

  it("does not inherit Classic's stalemate, because an attacked square is not forbidden", () => {
    // The cornered-king vector is a draw in Classic and nothing at all here: the black king may step onto a square
    // the queen covers, so it still has moves. Anti-Chess's own stalemate needs a smothered side, not an attacked
    // one — which is why `anti/mandatory-capture-refused` and not a stalemate vector carries this rule's weight.
    const fen = "7k/5Q2/6K1/8/8/8/8/8 b - - 0 1";
    expect(hasLegalMove(requireFen(fen))).toBe(false);
    expect(adjudicate(requireFen(fen))).toEqual({ kind: "draw", reason: "stalemate" });
    expect(hasLegalMove(antiFen(fen))).toBe(true);
    expect(adjudicate(antiFen(fen))).toEqual({ kind: "ongoing" });
  });

  /**
   * The witness for the no-move branch, found by a seeded search over legal Anti-Chess games (2026-12-23).
   *
   * 77 plies from the standard position, and **both kings are gone** — which Anti-Chess permits, and which no other
   * ruleset here does. What is left is three white pieces and two black pawns, each blocked head-on by a white pawn
   * with both capture squares empty: `a5` by `a4`, `c5` by `c4`. Black is to move, has two pieces, and has nothing
   * to play.
   *
   * The referee's order answers this with rule 3, not with a draw: neither side has zero pieces, so the count says
   * nothing, and "cannot move" is a win for the side that cannot move. A classic read-off calls the same board a
   * stalemate. This is also why the position is hand-played rather than pinned as a vector — an anti vector must
   * begin at the standard position, and this one only exists after 77 specific plies.
   */
  it("wins by having pieces and no move, on a witness reached by play", () => {
    const moves: ReadonlyArray<readonly [number, number, Promotion]> = [
      [11, 19, 0], [50, 34, 0], [12, 28, 0], [62, 45, 0], [15, 31, 0], [45, 28, 0],
      [19, 28, 0], [55, 47, 0], [2, 47, 0], [63, 47, 0], [3, 51, 0], [59, 51, 0],
      [5, 26, 0], [47, 31, 0], [7, 31, 0], [51, 27, 0], [26, 53, 0], [27, 13, 0],
      [53, 60, 0], [13, 14, 0], [6, 12, 0], [14, 28, 0], [31, 28, 0], [49, 33, 0],
      [28, 52, 0], [61, 52, 0], [60, 33, 0], [58, 23, 0], [4, 13, 0], [57, 40, 0],
      [33, 40, 0], [56, 61, 0], [8, 16, 0], [61, 13, 0], [40, 26, 0], [13, 12, 0],
      [26, 12, 0], [52, 31, 0], [0, 8, 0], [23, 58, 0], [12, 40, 0], [58, 40, 0],
      [16, 24, 0], [54, 38, 0], [8, 0, 0], [40, 58, 0], [9, 17, 0], [58, 51, 0],
      [0, 16, 0], [51, 24, 0], [17, 24, 0], [31, 13, 0], [16, 21, 0], [13, 31, 0],
      [21, 17, 0], [31, 13, 0], [10, 26, 0], [48, 32, 0], [17, 22, 0], [13, 22, 0],
      [1, 16, 0], [22, 15, 0], [16, 1, 0], [15, 57, 0], [1, 11, 0], [57, 22, 0],
      [11, 28, 0], [22, 57, 0], [28, 38, 0], [57, 29, 0], [38, 53, 0], [29, 50, 0],
      [53, 47, 0], [50, 15, 0], [47, 53, 0], [15, 43, 0], [53, 43, 0],
    ];

    let game = newGame(antiStart());
    for (const [from, to, promotion] of moves) {
      const move: Move = { from, to, promotion };
      // Every ply is a legal anti move: the pieces allow it, and no capture was on offer and skipped.
      expect(isPseudoLegal(game.position, move)).toBe(true);
      expect(captureWasMissed(game.position, move)).toBe(false);
      const played = playMove(game, move);
      if (played === null) throw new Error(`the witness refuses ${from}-${to}`);
      game = played;
      // Every earlier position is a game still being played, so the last one really is the first terminal one.
      if (game.moves.length < moves.length) {
        expect(adjudicate(game.position, { keys: game.keys })).toEqual({ kind: "ongoing" });
      }
    }

    expect(toFen(game.position)).toBe("8/8/3N4/p1p5/P1P5/8/8/8 b - - 0 39");
    expect(pieceCount(game.position, WHITE)).toBe(3);
    expect(pieceCount(game.position, BLACK)).toBe(2);
    expect(hasLegalMove(game.position)).toBe(false);
    expect(antiOutcome(game.position, { keys: game.keys })).toEqual({
      kind: "anti-win",
      winner: BLACK,
      reason: "the-loser-has-no-move",
    });
  });

  it("puts losing every piece ahead of the clock", () => {
    // Everything about the clock says draw; one side having nothing says the game is over, and it says it first.
    const squares = new Uint8Array(64);
    squares[square("e8")] = piece(BLACK, KING);
    const position: Position = { ...antiStart(), squares, halfmoveClock: 100 };
    expect(antiOutcome(position, { keys: [positionKey(position), positionKey(position)] })).toEqual({
      kind: "anti-win",
      winner: WHITE,
      reason: "the-loser-has-no-pieces",
    });
  });

  it("calls two opposite-coloured bishops, and nothing else, dead", () => {
    expect(deadAnti(board([["c1", piece(WHITE, BISHOP)], ["b3", piece(BLACK, BISHOP)]], WHITE))).toBe(true);
    expect(antiOutcome(board([["c1", piece(WHITE, BISHOP)], ["b3", piece(BLACK, BISHOP)]], WHITE))).toEqual({
      kind: "draw",
      reason: "dead-position",
    });
  });

  it("refuses to widen the dead test", () => {
    // One colour of bishop: those two can never meet either, but the predicate does not claim it.
    expect(deadAnti(board([["c1", piece(WHITE, BISHOP)], ["a3", piece(BLACK, BISHOP)]], WHITE))).toBe(false);
    // A king on the board is material, so the position is not the case the proof covers.
    expect(
      deadAnti(
        board(
          [
            ["c1", piece(WHITE, BISHOP)],
            ["b3", piece(BLACK, BISHOP)],
            ["e1", piece(WHITE, KING)],
            ["e8", piece(BLACK, KING)],
          ],
          WHITE,
        ),
      ),
    ).toBe(false);
  });
});
