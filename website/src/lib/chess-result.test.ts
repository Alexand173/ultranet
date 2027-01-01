import { describe, expect, it } from "vitest";
import chessVectors from "@/lib/chess-vectors.generated.json";
import {
  buildResultPayload,
  frameResultPayload,
  ResultPayloadError,
  resultPayloadHex,
  RESULT_PAYLOAD_VERSION,
  RESULT_FLAG_DRAW_AGREED,
  RESULT_FLAG_FEN_START,
  RESULT_HEADER_BYTES,
  RESULT_HEADER_BYTES_V2,
  RESULT_MAX_DAY,
  toHex,
  type ResultPayloadOptions,
} from "@/lib/chess-result";
import { MODE_RULES, PLAY_MODES, type PlayMode } from "@/lib/chess-ui";
import {
  judgeFrame,
  newGame,
  OUTCOME_CANCELLED,
  OUTCOME_LOSS,
  OUTCOME_TIE,
  OUTCOME_WIN,
  parseFen,
  parseSquare,
  playMove,
  positionKey,
  standardPosition,
  START_FEN,
  toFen,
  VARIANT_ANTI,
  VARIANT_CLASSIC,
  VARIANT_RANDOM,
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

/** The standard start under Anti-Chess: the same pieces, no castling rights. */
function antiStart(): Position {
  const position = parseFen(START_FEN, VARIANT_ANTI);
  if (position === null) throw new Error("the anti start must parse");
  return position;
}

/**
 * `result/v2`, which is one byte longer and names the ruleset.
 *
 * The proof is the same as v1's: the bytes go through `judgeFrame`, and the referee answers them. What matters here
 * is that the variant byte is where v2 says it is — a payload at v1's offsets would put the variant where the flags
 * belong and be refused, or worse, be read as a different game.
 */
describe("the result/v2 payload", () => {
  it("names the variant where v1 keeps its flags, and is judged", () => {
    const payload = buildResultPayload({ game: foolsMate(), ...CLASSIC, variant: VARIANT_CLASSIC });
    expect(payload).toHaveLength(RESULT_HEADER_BYTES_V2 + 4 * 3);
    expect(payload[0]).toBe(2);
    expect(payload[11]).toBe(VARIANT_CLASSIC);
    expect(payload[12]).toBe(0); // flags: no start, and no agreement bit to set
    expect(new DataView(payload.buffer).getUint16(14, true)).toBe(4);
    // The verdict is the game, not the version: the same mate, under v2's digest domain.
    expect(judgeFrame(frameResultPayload(payload, PLAYER)).outcome).toBe(OUTCOME_LOSS);
  });

  it("carries an Anti-Chess game the referee judges as Anti-Chess", () => {
    const game = play(antiStart(), [move("e2", "e4"), move("e7", "e5")]);
    const payload = buildResultPayload({ game, ...CLASSIC, variant: VARIANT_ANTI });
    expect(payload[11]).toBe(VARIANT_ANTI);
    expect(payload).toHaveLength(RESULT_HEADER_BYTES_V2 + 2 * 3);
    const verdict = judgeFrame(frameResultPayload(payload, PLAYER));
    expect(verdict.outcome).toBe(OUTCOME_CANCELLED);
    expect(verdict.score).toBe(2);
  });

  it("carries a Random start, which is the one thing v2 still spells out", () => {
    const fen = "1nbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w - - 0 1";
    const start = parseFen(fen, VARIANT_RANDOM);
    if (start === null) throw new Error("the Random fixture must parse");
    const game = play(start, [move("e2", "e4")]);
    const payload = buildResultPayload({ game, ...CLASSIC, variant: VARIANT_RANDOM });
    expect(payload[11]).toBe(VARIANT_RANDOM);
    expect(payload[12]).toBe(RESULT_FLAG_FEN_START);
    expect(payload).toHaveLength(RESULT_HEADER_BYTES_V2 + 1 + fen.length + 3);
    expect(judgeFrame(frameResultPayload(payload, PLAYER)).outcome).toBe(OUTCOME_CANCELLED);
  });

  it("refuses a start in an anti payload, which the referee would refuse", () => {
    const start = parseFen("1nbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w - - 0 1", VARIANT_ANTI);
    if (start === null) throw new Error("the fixture must parse");
    expect(() => buildResultPayload({ game: play(start, []), ...CLASSIC, variant: VARIANT_ANTI })).toThrow(
      ResultPayloadError,
    );
  });

  it("refuses the agreement flag, which v2 does not have", () => {
    expect(() =>
      buildResultPayload({
        game: foolsMate(),
        ...CLASSIC,
        claimed: "draw",
        drawAgreed: true,
        variant: VARIANT_CLASSIC,
      }),
    ).toThrow(ResultPayloadError);
    // v1 still writes it, so the refusal is about the version and not about agreements. The game is a quiet one:
    // an agreement cannot outrank a mate, which is why the pinned draw-agreed vector is not a mate either.
    const quiet = play(standardPosition(), [move("e2", "e4"), move("e7", "e5")]);
    const v1 = buildResultPayload({ game: quiet, ...CLASSIC, claimed: "draw", drawAgreed: true });
    expect(v1[11] & RESULT_FLAG_DRAW_AGREED).toBe(RESULT_FLAG_DRAW_AGREED);
    expect(judgeFrame(frameResultPayload(v1, PLAYER)).outcome).toBe(OUTCOME_TIE);
  });

  /**
   * The one thing two encoders can disagree about without either being obviously wrong: the offsets.
   *
   * The literal is written out from the v2 layout — version, game, chain, day, side, variant, flags, claim, plies,
   * then three moves — rather than from this encoder. The Android suite pins the same 50 characters
   * (`ChessResignationTest.the_same_anti_game_is_the_same_bytes_on_both_clients`), so both clients agree with a third
   * source instead of with each other.
   */
  it("writes the same bytes Android writes for the same anti game", () => {
    const game = play(antiStart(), [move("e2", "e4"), move("d7", "d5"), move("e4", "d5")]);
    const payload = buildResultPayload({
      game,
      chainId: 3,
      day: 20_000,
      playerSide: WHITE,
      claimed: "win",
      variant: VARIANT_ANTI,
    });
    expect(toHex(payload)).toBe("020203000000204e00000002000103000c1c003323001c2300");
  });

  it("refuses a variant the board did not play under", () => {
    expect(() => buildResultPayload({ game: foolsMate(), ...CLASSIC, variant: VARIANT_ANTI })).toThrow(
      ResultPayloadError,
    );
  });
});

/**
 * What each of the two screens actually puts on the wire, per mode.
 *
 * The suites above prove the encoder against the referee's own vectors. This one proves the *decision* about which
 * version to build, because that decision lives a layer up: `ChessPlay` passes `MODE_RULES[gameMode].variant`, so that
 * table is the only place a mode's version is chosen, and `ChessPvp` passes no variant at all because a signed event
 * carries no mode and the service refuses `result/v2` there by name.
 *
 * The classic literal is shared on purpose: the Android suite pins the same 30 bytes
 * (`ChessResignationTest.the_classic_game_is_the_bytes_the_web_suite_and_the_referee_pin`) and the service replays them
 * (`games::tests::chess_verified::the_classic_payload_both_clients_write_is_replayed_by_the_service`). Two clients
 * agreeing with each other proves nothing; both agreeing with the referee is the claim worth pinning.
 */
describe("what each screen sends", () => {
  const randomStart = (): Position => {
    const start = parseFen("1nbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w - - 0 1", VARIANT_RANDOM);
    if (start === null) throw new Error("the Random fixture must parse");
    return start;
  };

  it("sends the classic bytes the phone and the service also pin", () => {
    const payload = buildResultPayload({ game: foolsMate(), ...CLASSIC });
    expect(toHex(payload)).toBe("010203000000204e000000000004000d15003424000e1e003b1f00");
  });

  it("builds the version MODE_RULES asks for, for every mode the page offers", () => {
    const fixtures: Record<PlayMode, ChessGame> = {
      classic: foolsMate(),
      random: play(randomStart(), [move("e2", "e4")]),
      anti: play(antiStart(), [move("e2", "e4")]),
    };
    // Classic is the version `result/v1` was written for; the other two name a ruleset v1 cannot carry.
    expect(RESULT_PAYLOAD_VERSION).toBe(1);
    for (const mode of PLAY_MODES) {
      const variant = MODE_RULES[mode].variant;
      const payload = buildResultPayload({
        game: fixtures[mode],
        chainId: 3,
        day: 20_000,
        playerSide: WHITE,
        claimed: "unfinished",
        variant,
      });
      expect(payload[0], mode).toBe(variant === undefined ? 1 : 2);
      if (variant === undefined) {
        expect(mode).toBe("classic");
      } else {
        // Where v2 puts it — at 11, which v1 uses for flags.
        expect(payload[11], mode).toBe(variant);
      }
    }
  });

  it("files a PvP ending on v1, which is the only version the event route reads", () => {
    // The shape `ChessPvp.fileEvent` builds: no `variant`, so a v1 payload. The alternative is discovering the
    // service's refusal after a whole game has been played.
    const hex = resultPayloadHex({
      game: foolsMate(),
      chainId: 3,
      day: 20_000,
      playerSide: WHITE,
      claimed: "win",
    });
    expect(hex.slice(0, 2)).toBe("01");
  });
});
