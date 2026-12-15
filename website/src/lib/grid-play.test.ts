import { describe, expect, it } from "vitest";

import {
  OPEN_EAST,
  OPEN_NORTH,
  OPEN_SOUTH,
  OPEN_WEST,
  TILE_BEND,
  TILE_STRAIGHT,
  TILE_TERMINAL,
  TILE_WALL,
  answerFor,
  armsAfter,
  boardView,
  buildAnswerRequest,
  dayProgress,
  freshTurns,
  isRotatable,
  movesFor,
  parseGridDay,
  recordedVerdicts,
  rotate,
  verdictFromResponse,
  type GridLevel,
} from "@/lib/grid-play";

function cell(kind: number, orientation: number, period: number, arms: number[]) {
  return { k: kind, o: orientation, p: period, a: arms };
}

/** A 3×1 board: terminal, a turnable bend, terminal. */
function board(): Record<string, unknown> {
  return {
    date: "2026-12-12",
    levels: 10,
    puzzles: [
      {
        level: 0,
        width: 3,
        height: 1,
        source: 0,
        target: 2,
        par: 2,
        cells: [
          cell(TILE_TERMINAL, 0, 1, [15, 15, 15, 15]),
          // A bend at orientation 0 is north+east; each quarter turn moves the pair clockwise.
          cell(TILE_BEND, 0, 4, [
            OPEN_NORTH | OPEN_EAST,
            OPEN_EAST | OPEN_SOUTH,
            OPEN_SOUTH | OPEN_WEST,
            OPEN_WEST | OPEN_NORTH,
          ]),
          cell(TILE_TERMINAL, 0, 1, [15, 15, 15, 15]),
        ],
      },
      {
        level: 1,
        width: 4,
        height: 4,
        source: 0,
        target: 15,
        par: 5,
        cells: Array.from({ length: 16 }, () => cell(TILE_WALL, 0, 1, [0, 0, 0, 0])),
      },
    ],
  };
}

function level(payload = board()): GridLevel {
  const day = parseGridDay(payload);
  if (!day) throw new Error("the fixture must parse");
  return day.levels[0];
}

describe("reading a published day", () => {
  it("reads every board, with the arms the engine sent for each quarter turn", () => {
    const day = parseGridDay(board());
    expect(day?.date).toBe("2026-12-12");
    expect(day?.levels).toHaveLength(2);
    const first = day!.levels[0];
    expect(first).toMatchObject({ level: 0, width: 3, height: 1, source: 0, target: 2, par: 2 });
    expect(first.cells).toHaveLength(3);
    expect(first.cells[1]).toEqual({
      kind: TILE_BEND,
      orientation: 0,
      period: 4,
      arms: [OPEN_NORTH | OPEN_EAST, OPEN_EAST | OPEN_SOUTH, OPEN_SOUTH | OPEN_WEST, OPEN_WEST | OPEN_NORTH],
    });
  });

  it("answers null for a service that does not publish boards yet", () => {
    const withoutBoards = board();
    delete withoutBoards.puzzles;
    expect(parseGridDay(withoutBoards)).toBeNull();
    expect(parseGridDay({ ...board(), puzzles: [] })).toBeNull();
    expect(parseGridDay(null)).toBeNull();
    expect(parseGridDay("not a day")).toBeNull();
  });

  it("refuses a board it cannot draw, rather than drawing part of it", () => {
    const short = board();
    (short.puzzles as Record<string, unknown>[])[0].cells = [cell(TILE_TERMINAL, 0, 1, [15, 15, 15, 15])];
    expect(parseGridDay(short)).toBeNull();

    const badOrientation = board();
    ((badOrientation.puzzles as Record<string, unknown>[])[0].cells as Record<string, unknown>[])[1].o = 4;
    expect(parseGridDay(badOrientation)).toBeNull();

    const badArms = board();
    ((badArms.puzzles as Record<string, unknown>[])[0].cells as Record<string, unknown>[])[1].a = [0, 0, 0];
    expect(parseGridDay(badArms)).toBeNull();

    const outOfRange = board();
    (outOfRange.puzzles as Record<string, unknown>[])[0].source = 9;
    expect(parseGridDay(outOfRange)).toBeNull();
  });
});

describe("drawing a tile", () => {
  it("shows the arms the service sent for the turn the player is on", () => {
    const bend = level().cells[1];
    expect(armsAfter(bend, 0)).toBe(OPEN_NORTH | OPEN_EAST);
    expect(armsAfter(bend, 1)).toBe(OPEN_EAST | OPEN_SOUTH);
    expect(armsAfter(bend, 3)).toBe(OPEN_WEST | OPEN_NORTH);
    // A full period is the board the player started with, and so is a period and a quarter.
    expect(armsAfter(bend, 4)).toBe(OPEN_NORTH | OPEN_EAST);
    expect(armsAfter(bend, 5)).toBe(OPEN_EAST | OPEN_SOUTH);
  });

  it("cannot be turned when the service says the tile has a period of one", () => {
    const fixed = level().cells[0];
    expect(isRotatable(fixed)).toBe(false);
    expect(isRotatable(level().cells[1])).toBe(true);
  });

  it("draws the board as published, however the tile arrived oriented", () => {
    // `a[0]` is the tile where the service put it: the engine builds the four masks as
    // `Tile { kind, orientation: (o + turn) % period }.arms()`, so the array is indexed by *turns*, not by
    // absolute orientation. Indexing it with `o + turns` draws a different quarter turn than the one the
    // player is on — the board on screen stops being the board the answer is judged against.
    // A bend that arrived at south+west: the engine sends the four masks from there, so `a[0]` is south+west
    // even though `o` is 2. Reading `a[o]` drew north+east — a quarter turn the player was not on.
    const bend = {
      kind: TILE_BEND,
      orientation: 2,
      period: 4,
      arms: [
        OPEN_SOUTH | OPEN_WEST,
        OPEN_WEST | OPEN_NORTH,
        OPEN_NORTH | OPEN_EAST,
        OPEN_EAST | OPEN_SOUTH,
      ],
    };
    expect(armsAfter(bend, 0)).toBe(OPEN_SOUTH | OPEN_WEST);
    expect(armsAfter(bend, 1)).toBe(OPEN_WEST | OPEN_NORTH);
    expect(armsAfter(bend, 2)).toBe(OPEN_NORTH | OPEN_EAST);
    expect(armsAfter(bend, 3)).toBe(OPEN_EAST | OPEN_SOUTH);

    // A two-state tile shows the same split: orientation 1 is not "one turn already applied".
    const straight = {
      kind: TILE_STRAIGHT,
      orientation: 1,
      period: 2,
      arms: [OPEN_EAST | OPEN_WEST, OPEN_NORTH | OPEN_SOUTH],
    };
    expect(armsAfter(straight, 0)).toBe(OPEN_EAST | OPEN_WEST);
    expect(armsAfter(straight, 1)).toBe(OPEN_NORTH | OPEN_SOUTH);
    expect(armsAfter(straight, 2)).toBe(OPEN_EAST | OPEN_WEST);
  });

  it("sends the turns that solve the board it drew", () => {
    // The whole defect in one assertion: a tile that arrives turned is drawn at rest, one quarter turn
    // later it is drawn turned once, and the answer names exactly that cell and count.
    const day = parseGridDay({
      date: "2026-12-12",
      puzzles: [
        {
          level: 0,
          width: 3,
          height: 1,
          source: 0,
          target: 2,
          par: 1,
          cells: [
            cell(TILE_TERMINAL, 0, 1, [15, 15, 15, 15]),
            // Arrived at orientation 1: east+south. One turn makes it south+west.
            cell(TILE_BEND, 1, 4, [
              OPEN_EAST | OPEN_SOUTH,
              OPEN_SOUTH | OPEN_WEST,
              OPEN_WEST | OPEN_NORTH,
              OPEN_NORTH | OPEN_EAST,
            ]),
            cell(TILE_TERMINAL, 0, 1, [15, 15, 15, 15]),
          ],
        },
      ],
    });
    if (!day) throw new Error("the fixture must parse");
    const board = day.levels[0];

    const atRest = boardView(board, freshTurns(board));
    expect(atRest[1].arms).toBe(OPEN_EAST | OPEN_SOUTH);

    const turned = rotate(board, freshTurns(board), 1);
    expect(boardView(board, turned)[1].arms).toBe(OPEN_SOUTH | OPEN_WEST);
    expect(answerFor(board, turned)).toEqual([{ cell: 1, turns: 1 }]);
  });
});

describe("applying the player's turns", () => {
  it("wraps at the tile's period instead of counting forever", () => {
    const board = level();
    let turns = freshTurns(board);
    for (let press = 0; press < 5; press += 1) turns = rotate(board, turns, 1);
    // Five quarter turns on a four-turn tile is one quarter turn: the drawn board and the move count agree.
    expect(turns[1]).toBe(1);
    expect(armsAfter(board.cells[1], turns[1])).toBe(OPEN_EAST | OPEN_SOUTH);
    expect(movesFor(board, turns)).toBe(1);
  });

  it("leaves a fixed tile alone, even when it is pressed", () => {
    const board = level();
    const turns = rotate(board, freshTurns(board), 0);
    expect(turns[0]).toBe(0);
    expect(movesFor(board, turns)).toBe(0);
  });

  it("counts the turns that still stand, not the presses", () => {
    const board = level();
    let turns = freshTurns(board);
    turns = rotate(board, rotate(board, rotate(board, rotate(board, turns, 1), 1), 1), 1);
    expect(movesFor(board, turns)).toBe(0);
    expect(answerFor(board, turns)).toEqual([]);
  });

  it("sends only the cells that were turned, in ascending order", () => {
    const board = level();
    let turns = freshTurns(board);
    turns = rotate(board, turns, 1);
    turns = rotate(board, turns, 1);
    expect(answerFor(board, turns)).toEqual([{ cell: 1, turns: 2 }]);
  });
});

describe("the board the page draws", () => {
  it("draws every cell, with its row, column, arms and whether it can be turned", () => {
    const board = level();
    const view = boardView(board, freshTurns(board));
    expect(view).toHaveLength(3);
    expect(view[0]).toMatchObject({ index: 0, row: 1, column: 1, isSource: true, isTarget: false, rotatable: false });
    expect(view[1]).toMatchObject({ index: 1, row: 1, column: 2, isSource: false, isTarget: false, rotatable: true });
    expect(view[1].arms).toBe(OPEN_NORTH | OPEN_EAST);
    expect(view[2]).toMatchObject({ index: 2, row: 1, column: 3, isSource: false, isTarget: true });
  });

  it("follows the player's turns, so what is drawn is what would be sent", () => {
    const board = level();
    const turned = rotate(board, freshTurns(board), 1);
    const view = boardView(board, turned);
    expect(view[1].arms).toBe(OPEN_EAST | OPEN_SOUTH);
    expect(view[0].arms).toBe(15);
    expect(answerFor(board, turned)).toEqual([{ cell: 1, turns: 1 }]);
  });

  it("carries the row and column of a wider board, not just its index", () => {
    const wider = parseGridDay({
      date: "2026-12-12",
      puzzles: [
        {
          level: 0,
          width: 4,
          height: 4,
          source: 0,
          target: 15,
          par: 4,
          cells: Array.from({ length: 16 }, () => cell(TILE_BEND, 0, 4, [3, 6, 12, 9])),
        },
      ],
    });
    expect(wider).not.toBeNull();
    if (!wider) throw new Error("the fixture must parse");
    const view = boardView(wider.levels[0], freshTurns(wider.levels[0]));
    expect(view[5]).toMatchObject({ index: 5, row: 2, column: 2 });
    expect(view[15]).toMatchObject({ row: 4, column: 4, isTarget: true });
  });
});

describe("the answer the service is asked to judge", () => {
  it("is the shape POST /api/games/grid/answers documents", () => {
    const board = level();
    const turns = rotate(board, freshTurns(board), 1);
    const request = buildAnswerRequest("2026-12-12", board, "ab".repeat(32), turns);
    expect(Object.keys(request).sort()).toEqual(["address", "answer", "date", "level"]);
    expect(request).toEqual({
      address: "ab".repeat(32),
      date: "2026-12-12",
      level: 0,
      answer: [{ cell: 1, turns: 1 }],
    });
  });
});

describe("reading the service's verdict", () => {
  it("reports a win with the numbers the service measured", () => {
    const verdict = verdictFromResponse({
      game: "grid",
      win: true,
      verified: true,
      outcome: "recorded",
      reward_units: 0,
      duplicate: false,
      grid: { moves: 2, connected: true, par: 2, limit: 40 },
    });
    expect(verdict).toEqual({
      win: true,
      verified: true,
      outcome: "recorded",
      reason: null,
      message: null,
      duplicate: false,
      moves: 2,
      connected: true,
      par: 2,
      limit: 40,
      recorded: false,
    });
  });

  it("reports a refusal in the service's own words", () => {
    const verdict = verdictFromResponse({
      game: "grid",
      win: false,
      verified: true,
      outcome: null,
      reason: null,
      message: "the answer does not connect the source to the target",
      duplicate: false,
      grid: { moves: 3, connected: false, par: 2, limit: 40 },
    });
    expect(verdict?.win).toBe(false);
    expect(verdict?.message).toContain("does not connect");
    expect(verdict?.connected).toBe(false);
  });

  it("answers null for a body that is not a verdict, rather than inventing a loss", () => {
    expect(verdictFromResponse({ success: true })).toBeNull();
    expect(verdictFromResponse({ win: "yes" })).toBeNull();
    expect(verdictFromResponse(null)).toBeNull();
  });
});

/** A verdict as the service returns it, trimmed to what the day summary reads. */
function verdict(win: boolean, moves: number | null, par: number) {
  return {
    win,
    verified: win,
    outcome: win ? "recorded" : null,
    reason: null,
    message: null,
    duplicate: false,
    moves,
    connected: win,
    par,
    limit: par + 2,
    recorded: false,
  };
}

describe("the day as a whole", () => {
  it("counts only levels the service called a win", () => {
    const day = parseGridDay(board());
    if (!day) throw new Error("the fixture must parse");

    expect(dayProgress(day, {})).toMatchObject({ solved: 0, total: 2, complete: false, nextLevel: 0 });
    // A board that was replayed and did not connect is not progress, whatever the page drew.
    expect(dayProgress(day, { 0: verdict(false, 3, 2) })).toMatchObject({ solved: 0, moves: 0, nextLevel: 0 });
    expect(dayProgress(day, { 0: verdict(true, 2, 2) })).toMatchObject({
      solved: 1,
      complete: false,
      moves: 2,
      par: 2,
      nextLevel: 1,
    });
  });

  it("is complete only when every level of the day has a win", () => {
    const day = parseGridDay(board());
    if (!day) throw new Error("the fixture must parse");

    expect(dayProgress(day, { 0: verdict(true, 2, 2), 1: verdict(true, 5, 5) })).toMatchObject({
      solved: 2,
      total: 2,
      complete: true,
      moves: 7,
      par: 7,
      nextLevel: null,
    });
  });

  it("measures par over the levels that were solved, not over the whole day", () => {
    const day = parseGridDay(board());
    if (!day) throw new Error("the fixture must parse");

    // Level 2 of this fixture is the 4×4: solving it first leaves level 1 as the next one to play.
    expect(dayProgress(day, { 1: verdict(true, 5, 5) })).toMatchObject({
      solved: 1,
      moves: 5,
      par: 5,
      nextLevel: 0,
      complete: false,
    });
  });
});

describe("a day the service has already recorded", () => {
  function recorded(levels: number[]): Record<string, unknown> {
    return {
      ...board(),
      solved: levels.map((level) => ({ level, moves: 2, verified: true, outcome: "recorded" })),
    };
  }

  it("reads the levels this player already won, and none from a service that does not publish them", () => {
    const day = parseGridDay(recorded([0]));
    expect(day?.solved).toEqual([{ level: 0, moves: 2, verified: true, outcome: "recorded" }]);
    // A service that predates the field leaves the boards readable, with nothing recorded.
    expect(parseGridDay(board())?.solved).toEqual([]);
  });

  it("drops an entry it cannot read instead of blanking the boards", () => {
    const day = parseGridDay({
      ...board(),
      solved: [
        { level: 0, moves: 2, verified: true, outcome: "recorded" },
        { level: 9, moves: 2, verified: true, outcome: "recorded" },
        { level: "0", moves: 2 },
        { level: 0, moves: 3, verified: false, outcome: "rewarded" },
        "junk",
      ],
    });
    expect(day?.levels).toHaveLength(2);
    // The same level answered twice is one level; the level outside this day's set is not progress on it.
    expect(day?.solved).toHaveLength(1);
    expect(day?.solved[0]).toMatchObject({ level: 0, moves: 2 });
  });

  it("counts a recorded win as a win, so a reloaded day is complete with nothing submitted", () => {
    const day = parseGridDay(recorded([0, 1]));
    if (!day) throw new Error("the fixture must parse");
    const seeded = recordedVerdicts(day);

    expect(seeded[0]).toMatchObject({
      win: true,
      verified: true,
      moves: 2,
      par: 2,
      recorded: true,
      duplicate: false,
    });
    expect(seeded[1]).toMatchObject({ win: true, par: 5, recorded: true });
    expect(dayProgress(day, seeded)).toMatchObject({
      solved: 2,
      total: 2,
      complete: true,
      nextLevel: null,
      moves: 4,
      par: 7,
    });
  });

  it("opens a partly recorded day on the first level without a win", () => {
    const day = parseGridDay(recorded([0]));
    if (!day) throw new Error("the fixture must parse");
    expect(dayProgress(day, recordedVerdicts(day))).toMatchObject({
      solved: 1,
      complete: false,
      nextLevel: 1,
    });
  });

  it("does not label a live verdict as recorded, so the panel can tell the two apart", () => {
    expect(verdictFromResponse({ win: true, grid: { moves: 2 } })?.recorded).toBe(false);
  });
});

describe("the day's reward", () => {
  const both = { 0: verdict(true, 2, 2), 1: verdict(true, 5, 5) };

  it("reads the completion the service recorded and reports it only once the day is finished", () => {
    const day = parseGridDay({
      ...board(),
      completion: { units: 30, outcome: "rewarded", reason: null, message: null },
    });
    if (!day) throw new Error("the fixture must parse");

    expect(day.completion).toMatchObject({ units: 30, outcome: "rewarded" });
    // Unfinished: no reward to report, whatever the payload carries.
    expect(dayProgress(day, { 0: verdict(true, 2, 2) })).toMatchObject({
      complete: false,
      rewardUnits: null,
      rewardState: null,
    });
    expect(dayProgress(day, both)).toMatchObject({
      complete: true,
      rewardUnits: 30,
      rewardState: "rewarded",
      rewardReason: null,
    });
  });

  it("reports a finished day that was recorded and not paid, with the service's reason", () => {
    const day = parseGridDay({
      ...board(),
      completion: {
        units: 0,
        outcome: "recorded",
        reason: "pool_low",
        message: "The rewards pool is low, so rewards are paused until it is topped up.",
      },
    });
    if (!day) throw new Error("the fixture must parse");

    expect(dayProgress(day, both)).toMatchObject({
      complete: true,
      rewardUnits: 0,
      rewardState: "recorded",
      rewardReason: "pool_low",
    });
  });

  it("reports nothing for a service that publishes no completion, rather than inventing a prize", () => {
    const day = parseGridDay(board());
    if (!day) throw new Error("the fixture must parse");

    expect(day.completion).toBeNull();
    expect(dayProgress(day, both)).toMatchObject({ complete: true, rewardUnits: null, rewardState: null });
  });
});
