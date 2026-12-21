import { describe, expect, it } from "vitest";
import chessVectors from "@/lib/chess-vectors.generated.json";
import {
  buildResultPayload,
  frameResultPayload,
  ResultPayloadError,
  resultPayloadHex,
  RESULT_FLAG_FEN_START,
  RESULT_HEADER_BYTES,
  RESULT_MAX_DAY,
  toHex,
  type ResultPayloadOptions,
} from "@/lib/chess-result";
import {
  judgeFrame,
  newGame,
  OUTCOME_CANCELLED,
  OUTCOME_LOSS,
  OUTCOME_WIN,
  parseFen,
  parseSquare,
  playMove,
  positionKey,
  standardPosition,
  toFen,
  WHITE,
  type ChessGame,
  type Move,
  type Position,
} from "@/lib/chess-rules";

/**
 * The builder's proof is a vector, not an opinion: the fools-mate vector is the ABI frame the shipped referee was
 * fed, so a payload that frames to exactly those bytes is the payload that produces those 38 output bytes.
 */

interface Vector {
  readonly name: string;
  readonly input: string;
  readonly expected: string;
  readonly outcome: number;
}

const vectors: readonly Vector[] = chessVectors.vectors;

function vector(name: string): Vector {
  const found = vectors.find((candidate) => candidate.name === name);
  if (found === undefined) throw new Error(`the \`${name}\` vector is missing`);
  return found;
}

function square(name: string): number {
  const index = parseSquare(name);
  if (index === null) throw new Error(`\`${name}\` is not a square`);
  return index;
}

function move(from: string, to: string): Move {
  return { from: square(from), to: square(to), promotion: 0 };
}

function play(start: Position, moves: readonly Move[]): ChessGame {
  let game = newGame(start);
  for (const candidate of moves) {
    const next = playMove(game, candidate);
    if (next === null) throw new Error(`the fixture's move ${candidate.from}->${candidate.to} is not legal`);
    game = next;
  }
  return game;
}

/** Fool's mate: 1. f3 e5 2. g4 Qh4# — the game the pinned vector replays, with White as the reporting player. */
function foolsMate(): ChessGame {
  return play(standardPosition(), [move("f2", "f3"), move("e7", "e5"), move("g2", "g4"), move("d8", "h4")]);
}

const PLAYER = "2b".repeat(32);
const CLASSIC = { chainId: 3, day: 20_000, playerSide: WHITE, claimed: "unfinished" } as const;

describe("the result/v1 payload", () => {
  it("frames the fools mate to the exact bytes the referee was fed", () => {
    const pinned = vector("fools-mate/white-is-mated");
    const payload = buildResultPayload({ game: foolsMate(), ...CLASSIC });
    expect(toHex(frameResultPayload(payload, PLAYER))).toBe(pinned.input);
  });

  it("produces the pinned 38-byte verdict, with its outcome, score and digest", () => {
    const pinned = vector("fools-mate/white-is-mated");
    const game = foolsMate();
    const verdict = judgeFrame(frameResultPayload(buildResultPayload({ game, ...CLASSIC }), PLAYER));

    expect(toHex(verdict.bytes)).toBe(pinned.expected);
    expect(verdict.bytes).toHaveLength(38);
    expect(verdict.outcome).toBe(OUTCOME_LOSS);
    expect(verdict.outcome).toBe(pinned.outcome);
    expect(verdict.score).toBe(4);
    // The reported game is the same four plies the receipt will carry.
    expect(game.moves).toHaveLength(verdict.score);
    expect(toHex(verdict.digest)).toBe(pinned.expected.slice(12));
  });

  it("commits a win claim without letting it change the verdict", () => {
    const quiet = buildResultPayload({ game: foolsMate(), ...CLASSIC });
    const claimed = buildResultPayload({ game: foolsMate(), ...CLASSIC, claimed: "win" });

    // One byte, and only the claim byte: everything the board played is identical.
    expect(claimed).toHaveLength(quiet.length);
    const differing: number[] = [];
    for (let index = 0; index < claimed.length; index += 1) {
      if (claimed[index] !== quiet[index]) differing.push(index);
    }
    expect(differing).toEqual([12]);

    const quietVerdict = judgeFrame(frameResultPayload(quiet, PLAYER));
    const claimVerdict = judgeFrame(frameResultPayload(claimed, PLAYER));
    expect(claimVerdict.outcome).toBe(quietVerdict.outcome);
    expect(claimVerdict.digest).not.toEqual(quietVerdict.digest);

    // The same game from the other side of the board is a win for a black player.
    const black = judgeFrame(
      frameResultPayload(buildResultPayload({ game: foolsMate(), ...CLASSIC, playerSide: 1, claimed: "win" }), PLAYER),
    );
    expect(black.outcome).toBe(OUTCOME_WIN);
  });

  it("spends no bytes on the standard start, and carries a Random start", () => {
    const classic = buildResultPayload({ game: newGame(), ...CLASSIC });
    expect(classic).toHaveLength(RESULT_HEADER_BYTES);
    expect(classic[11] & RESULT_FLAG_FEN_START).toBe(0);
    expect(judgeFrame(frameResultPayload(classic, PLAYER)).outcome).toBe(OUTCOME_CANCELLED);

    // A server-issued Random position: validated, then carried. The referee reads the same position back.
    const randomFen = "1nbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w - - 0 1";
    const randomStart = parseFen(randomFen);
    if (randomStart === null) throw new Error("the Random fixture must parse");
    const random = buildResultPayload({ game: newGame(randomStart), ...CLASSIC });
    expect(random[11] & RESULT_FLAG_FEN_START).toBe(1);
    expect(random).toHaveLength(RESULT_HEADER_BYTES + 1 + randomFen.length);
    expect(toFen(randomStart)).toBe(randomFen);
    const verdict = judgeFrame(frameResultPayload(random, PLAYER));
    expect(verdict.outcome).toBe(OUTCOME_CANCELLED);
    expect(verdict.score).toBe(0);
  });

  it("refuses a request that could not be a payload", () => {
    const game = foolsMate();
    const refuses = (overrides: Partial<ResultPayloadOptions>) => {
      const why = Object.keys(overrides).join(",");
      expect(() => buildResultPayload({ game, ...CLASSIC, ...overrides }), why).toThrow(ResultPayloadError);
    };
    refuses({ chainId: 0 });
    refuses({ chainId: 0x1_0000_0000 });
    refuses({ chainId: 1.5 });
    refuses({ day: -1 });
    refuses({ day: RESULT_MAX_DAY + 1 });
    refuses({ playerSide: 2 as never });
    refuses({ claimed: "nonsense" as never });
    refuses({ claimed: "win", drawAgreed: true });

    // A payload carries at most 1,300 moves; a caller that hands one over is refused rather than truncated.
    const tooLong: ChessGame = {
      start: game.start,
      moves: Array.from({ length: 1_301 }, () => move("e2", "e4")),
      position: game.position,
      keys: [positionKey(game.start)],
    };
    refuses({ game: tooLong });
  });

  it("frames only a real address, and writes it as the referee's 32 bytes", () => {
    const payload = buildResultPayload({ game: foolsMate(), ...CLASSIC });
    expect(() => frameResultPayload(payload, "2b".repeat(31))).toThrow(ResultPayloadError);
    expect(() => frameResultPayload(payload, "zz".repeat(32))).toThrow(ResultPayloadError);

    const frame = frameResultPayload(payload, "AB".repeat(32));
    expect(frame).toHaveLength(37 + payload.length);
    expect(frame[0]).toBe(1);
    expect(new DataView(frame.buffer).getUint32(33, true)).toBe(payload.length);
    expect([...frame.slice(1, 33)]).toEqual(Array.from({ length: 32 }, () => 0xab));
  });

  it("offers the payload as the hex the report body takes", () => {
    const hex = resultPayloadHex({ game: foolsMate(), ...CLASSIC });
    expect(hex).toMatch(/^(?:[0-9a-f]{2})+$/);
    expect(hex.slice(0, 4)).toBe("0102");
    expect(hex).toHaveLength(2 * (RESULT_HEADER_BYTES + 4 * 3));
  });
});
