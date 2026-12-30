/**
 * What this site reads from a Grid day, and the little arithmetic a board needs to be drawn and played.
 *
 * The rules are not here. `par`, the tile kind, the period and the open sides in every quarter turn all come from
 * the service, which derives them from the engine (`src/ultragrid`). This module indexes what it was given: a tile
 * turned `n` times shows `arms[(orientation + n) % period]`. Legality, connectivity and the verdict are decided by
 * `POST /api/games/grid/answers` and by nothing on this page.
 *
 * Nor is the day's progress this page's own memory: `GET /api/games/grid/day` reports the levels the service has
 * already recorded for this address, which is how a day finished in another tab is still finished here.
 */

/** Open sides, as the engine numbers them: north 1, east 2, south 4, west 8. */
export const OPEN_NORTH = 1;
export const OPEN_EAST = 2;
export const OPEN_SOUTH = 4;
export const OPEN_WEST = 8;

/** Tile kinds, as the service publishes them (`TileKind` in `src/ultragrid/mod.rs`). */
export const TILE_WALL = 0;
export const TILE_TERMINAL = 1;
export const TILE_STRAIGHT = 2;
export const TILE_BEND = 3;
export const TILE_TEE = 4;
export const TILE_CROSS = 5;

export interface GridCell {
  /** Which tile this is; drawn, never interpreted. */
  readonly kind: number;
  /** The orientation the board arrived in. */
  readonly orientation: number;
  /** Quarter turns that bring the tile back to where it started. 1 means it cannot be turned. */
  readonly period: number;
  /** The engine's open sides for each quarter turn, indexed 0..4. */
  readonly arms: readonly number[];
}

export interface GridLevel {
  readonly level: number;
  readonly width: number;
  readonly height: number;
  /** Index of the terminal a route starts at. */
  readonly source: number;
  /** Index of the terminal the route must reach. */
  readonly target: number;
  /** Quarter turns the reference route costs. Achievable by construction; not claimed to be the minimum. */
  readonly par: number;
  readonly cells: readonly GridCell[];
}

/**
 * One level of the day this player already has a win for, as the service recorded it.
 *
 * The page does not decide this. `GET /api/games/grid/day` reads it from the wins the service stored, so a page
 * opened a second time knows which boards are done — the session is not the record, the service is.
 */
export interface SolvedLevel {
  readonly level: number;
  /** What the recorded win cost, or null when the service did not say. */
  readonly moves: number | null;
  readonly verified: boolean;
  /** `rewarded` or `recorded`, or null when the service named neither. */
  readonly outcome: string | null;
}

/**
 * What a finished day was worth, as the service recorded it.
 *
 * `units` is the reservation's amount when `outcome` is `rewarded`, and zero when it is `recorded`: a day whose
 * pool had no approved policy, or could not cover the reward, is still recorded and still anchored, and `reason`
 * says why it paid nothing. Base units, printed with six decimals by `formatUnits`.
 */
export interface GridCompletion {
  readonly units: number;
  /** `rewarded` or `recorded`, or null when the service named neither. */
  readonly outcome: string | null;
  readonly reason: string | null;
  readonly message: string | null;
}

export interface GridDay {
  readonly date: string;
  readonly levels: readonly GridLevel[];
  /** The levels this player has already won, oldest first. Empty for a service that does not publish them. */
  readonly solved: readonly SolvedLevel[];
  /** The day's own reward, once all ten boards are recorded. Null until then, and null on an older service. */
  readonly completion: GridCompletion | null;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function readInteger(value: unknown): number | null {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0 ? value : null;
}

function readCell(value: unknown): GridCell | null {
  if (!isRecord(value)) return null;
  const kind = readInteger(value.k);
  const orientation = readInteger(value.o);
  const period = readInteger(value.p);
  if (kind === null || kind > TILE_CROSS) return null;
  if (period === null || period < 1 || period > 4) return null;
  if (orientation === null || orientation >= period) return null;
  if (!Array.isArray(value.a) || value.a.length !== 4) return null;
  const arms: number[] = [];
  for (const arm of value.a) {
    const bits = readInteger(arm);
    if (bits === null || bits > 0b1111) return null;
    arms.push(bits);
  }
  return { kind, orientation, period, arms };
}

/**
 * The day as the page uses it, or `null` when the answer does not carry boards.
 *
 * `null` is also what a service that predates the boards returns. The page says that rather than drawing ten empty
 * levels, because an empty board is a claim that there is a game here.
 */
export function parseGridDay(payload: unknown): GridDay | null {
  if (!isRecord(payload)) return null;
  const date = typeof payload.date === "string" ? payload.date.trim() : "";
  if (!date) return null;
  if (!Array.isArray(payload.puzzles) || payload.puzzles.length === 0) return null;

  const levels: GridLevel[] = [];
  for (const row of payload.puzzles) {
    if (!isRecord(row)) return null;
    const level = readInteger(row.level);
    const width = readInteger(row.width);
    const height = readInteger(row.height);
    const source = readInteger(row.source);
    const target = readInteger(row.target);
    const par = readInteger(row.par);
    if (level === null || width === null || height === null) return null;
    if (source === null || target === null || par === null) return null;
    if (!Array.isArray(row.cells)) return null;
    if (row.cells.length !== width * height) return null;
    if (source >= row.cells.length || target >= row.cells.length) return null;

    const cells: GridCell[] = [];
    for (const raw of row.cells) {
      const cell = readCell(raw);
      if (!cell) return null;
      cells.push(cell);
    }
    levels.push({ level, width, height, source, target, par, cells });
  }
  return { date, levels, solved: readSolved(payload, levels), completion: readCompletion(payload) };
}

/**
 * The day's reward, or `null`.
 *
 * A service that predates this key sends nothing, and the panel then says the day was recorded rather than paid —
 * which is true of such an installation, and is why admitting it is better than inventing a number.
 */
function readCompletion(payload: Record<string, unknown>): GridCompletion | null {
  const raw = payload.completion;
  if (!isRecord(raw)) return null;
  const units = readInteger(raw.units);
  if (units === null) return null;
  return {
    units,
    outcome: typeof raw.outcome === "string" ? raw.outcome : null,
    reason: typeof raw.reason === "string" ? raw.reason : null,
    message: typeof raw.message === "string" ? raw.message : null,
  };
}

/**
 * The levels this player has already won, or none when the service does not publish them.
 *
 * An entry this client cannot read is dropped rather than failing the day. The boards are what gets drawn, so a
 * malformed entry must not blank them; and under-reporting progress is the safe direction, because the level is
 * then offered again and the service refuses the second record as a duplicate.
 */
function readSolved(payload: Record<string, unknown>, levels: readonly GridLevel[]): SolvedLevel[] {
  if (!Array.isArray(payload.solved)) return [];
  const known = new Set(levels.map((level) => level.level));
  const seen = new Set<number>();
  const solved: SolvedLevel[] = [];
  for (const row of payload.solved) {
    if (!isRecord(row)) continue;
    const level = readInteger(row.level);
    if (level === null || !known.has(level) || seen.has(level)) continue;
    seen.add(level);
    solved.push({
      level,
      moves: readInteger(row.moves),
      verified: row.verified === true,
      outcome: readText(row.outcome),
    });
  }
  return solved.sort((left, right) => left.level - right.level);
}

/**
 * How a tile looks after the turns the player has applied to it.
 *
 * `arms` is indexed by **quarter turns from where the board arrived**, not by absolute orientation: the service
 * builds the four masks as `Tile { kind, orientation: (o + turn) % period }.arms()` (`grid_puzzles_json` in
 * `src/games/api.rs`), so `arms[0]` is the tile exactly as published and `arms[n]` is that tile turned `n` times
 * clockwise — which is also what `POST /grid/answers` replays. Adding `orientation` to the index here drew a
 * different quarter turn than the one being played, so the board on screen was not the board the answer was
 * judged against: a route that connected in the picture was refused as "does not connect".
 */
export function armsAfter(cell: GridCell, turns: number): number {
  const period = cell.period;
  const step = ((turns % period) + period) % period;
  return cell.arms[step] ?? 0;
}

/** Whether a player may turn this tile at all. A period of one means every turn is the same board. */
export function isRotatable(cell: GridCell): boolean {
  return cell.period > 1;
}

/** A fresh board: every tile where the service put it. */
export function freshTurns(level: GridLevel): number[] {
  return level.cells.map(() => 0);
}

/**
 * A board for the page to draw when this browser has no wallet yet.
 *
 * It is a picture, not a served board: UltraGrid's day belongs to an address, so a visitor cannot be shown a real
 * one without signing in. Three tiles — a terminal at each end and one bend — which is what the game looks like. The
 * page labels it "example", and nothing here is submitted or counted.
 */
export const EXAMPLE_LEVEL: GridLevel = {
  level: 0,
  width: 3,
  height: 1,
  source: 0,
  target: 2,
  par: 2,
  cells: [
    { kind: TILE_TERMINAL, orientation: 0, period: 1, arms: [15, 15, 15, 15] },
    {
      kind: TILE_BEND,
      orientation: 0,
      period: 4,
      arms: [
        OPEN_NORTH | OPEN_EAST,
        OPEN_EAST | OPEN_SOUTH,
        OPEN_SOUTH | OPEN_WEST,
        OPEN_WEST | OPEN_NORTH,
      ],
    },
    { kind: TILE_TERMINAL, orientation: 0, period: 1, arms: [15, 15, 15, 15] },
  ],
};

/**
 * One quarter turn clockwise on `index`, modulo that tile's period.
 *
 * A tile whose period is one is returned untouched rather than counted: the service would net four turns on it to
 * zero, and a move counter that charged for that would overstate what the player did.
 */
export function rotate(level: GridLevel, turns: readonly number[], index: number): number[] {
  const next = [...turns];
  const cell = level.cells[index];
  if (!cell || !isRotatable(cell)) return next;
  next[index] = ((next[index] ?? 0) + 1) % cell.period;
  return next;
}

/** The turns that count, per cell: a tile turned a whole period is back where it started, so it is not a move. */
export function effectiveTurns(level: GridLevel, turns: readonly number[]): number[] {
  return level.cells.map((cell, index) => ((turns[index] ?? 0) % cell.period + cell.period) % cell.period);
}

/** What the player has spent so far, by the service's own count of quarter turns. */
export function movesFor(level: GridLevel, turns: readonly number[]): number {
  return effectiveTurns(level, turns).reduce((total, count) => total + count, 0);
}

/** The answer as the service takes it: one entry per cell actually turned, ascending. */
export function answerFor(level: GridLevel, turns: readonly number[]): { cell: number; turns: number }[] {
  const answer: { cell: number; turns: number }[] = [];
  effectiveTurns(level, turns).forEach((count, cell) => {
    if (count > 0) answer.push({ cell, turns: count });
  });
  return answer;
}

/** One cell as the board draws it. Everything here is read from the published tile, not decided. */
export interface BoardCellView {
  readonly index: number;
  readonly row: number;
  readonly column: number;
  readonly kind: number;
  /** The open sides for the turn the player is on. */
  readonly arms: number;
  readonly rotatable: boolean;
  readonly isSource: boolean;
  readonly isTarget: boolean;
}

/**
 * The whole board for the turns the player has applied.
 *
 * This is the one place the drawing is worked out, so the component is a map over it and a test can check what would
 * be drawn without a browser.
 */
export function boardView(level: GridLevel, turns: readonly number[]): BoardCellView[] {
  return level.cells.map((cell, index) => ({
    index,
    row: Math.floor(index / level.width) + 1,
    column: (index % level.width) + 1,
    kind: cell.kind,
    arms: armsAfter(cell, turns[index] ?? 0),
    rotatable: isRotatable(cell),
    isSource: index === level.source,
    isTarget: index === level.target,
  }));
}

/**
 * How far through the day the player is, counted only from wins the service holds.
 *
 * A level counts as solved when the service said `win`, whether that answer came back from this page's submission
 * or was read from the day when it loaded (`recordedVerdicts`). A level the service has no win for is not solved,
 * and nothing here infers it from the board. `moves` and `par` cover the solved levels only, so a partly finished
 * day is not measured against a par it has not played yet.
 */
export interface GridDayProgress {
  readonly solved: number;
  readonly total: number;
  /** Every level of the day has a win: there is nothing left to play today. */
  readonly complete: boolean;
  readonly moves: number;
  readonly par: number;
  /** The first level without a win, or `null` when the day is complete. */
  readonly nextLevel: number | null;
  /** What the finished day was worth, in base units — zero when it paid nothing, null while it is unfinished. */
  readonly rewardUnits: number | null;
  /** `rewarded`, `recorded`, or null while the day is unfinished. */
  readonly rewardState: string | null;
  /** Why a finished day paid nothing, when the service said why. */
  readonly rewardReason: string | null;
}

export function dayProgress(
  day: GridDay,
  verdicts: Readonly<Record<number, GridVerdict>>,
): GridDayProgress {
  let solved = 0;
  let moves = 0;
  let par = 0;
  let nextLevel: number | null = null;
  for (const level of day.levels) {
    const verdict = verdicts[level.level];
    if (verdict?.win !== true) {
      if (nextLevel === null) nextLevel = level.level;
      continue;
    }
    solved += 1;
    moves += verdict.moves ?? 0;
    par += level.par;
  }
  const complete = solved === day.levels.length && solved > 0;
  // The reward is the service's, read from the day, never inferred from ten wins: a day can be finished and
  // unpaid, and the panel has to be able to say which of the two it is.
  const completion = complete ? day.completion : null;
  return {
    solved,
    total: day.levels.length,
    complete,
    moves,
    par,
    nextLevel,
    rewardUnits: completion ? completion.units : null,
    rewardState: completion ? completion.outcome : null,
    rewardReason: completion ? completion.reason : null,
  };
}

/** The body `POST /api/games/grid/answers` expects. Field names are the service's, not this page's. */
export interface GridAnswerRequest {
  readonly address: string;
  readonly date: string;
  readonly level: number;
  readonly answer: readonly { cell: number; turns: number }[];
}

export function buildAnswerRequest(
  date: string,
  level: GridLevel,
  address: string,
  turns: readonly number[],
): GridAnswerRequest {
  return { address, date, level: level.level, answer: answerFor(level, turns) };
}

/** What the service said about one submitted answer. Every field is the service's own; nothing is inferred. */
export interface GridVerdict {
  readonly win: boolean;
  readonly verified: boolean;
  /** `rewarded` or `recorded`; null when it was not a win. */
  readonly outcome: string | null;
  readonly reason: string | null;
  readonly message: string | null;
  readonly duplicate: boolean;
  readonly moves: number | null;
  readonly connected: boolean | null;
  readonly par: number | null;
  readonly limit: number | null;
  /**
   * The service already held this win when the page loaded, so nothing was submitted in this session.
   *
   * It still counts as a win everywhere a verdict is counted; it only changes what the page says about it, and
   * it is why the board for that level is not offered again.
   */
  readonly recorded: boolean;
}

function readText(value: unknown): string | null {
  return typeof value === "string" && value.trim() !== "" ? value : null;
}

/**
 * The verdict, or `null` when the answer is not one this page can report.
 *
 * `null` here is not "you lost": it means the service answered something this client cannot read, and the page says
 * so instead of showing a win or a loss it invented.
 */
export function verdictFromResponse(payload: unknown): GridVerdict | null {
  if (!isRecord(payload)) return null;
  if (typeof payload.win !== "boolean") return null;
  const grid = isRecord(payload.grid) ? payload.grid : null;
  return {
    win: payload.win,
    verified: payload.verified === true,
    outcome: readText(payload.outcome),
    reason: readText(payload.reason),
    message: readText(payload.message),
    duplicate: payload.duplicate === true,
    moves: grid ? readInteger(grid.moves) : null,
    connected: grid && typeof grid.connected === "boolean" ? grid.connected : null,
    par: grid ? readInteger(grid.par) : null,
    limit: grid ? readInteger(grid.limit) : null,
    recorded: false,
  };
}

/**
 * The day's already-recorded wins, as the per-level state the page starts from.
 *
 * `recorded: true` says the service held this win before the page was opened, so the panel reports it as
 * recorded rather than as the answer just submitted. `connected` is true because the service accepted the
 * answer — a route it refuses is never stored — and `duplicate` stays false, since nothing was sent here.
 */
export function recordedVerdicts(day: GridDay): Record<number, GridVerdict> {
  const recorded: Record<number, GridVerdict> = {};
  for (const entry of day.solved) {
    const level = day.levels.find((candidate) => candidate.level === entry.level);
    if (!level) continue;
    recorded[entry.level] = {
      win: true,
      verified: entry.verified,
      outcome: entry.outcome,
      reason: null,
      message: null,
      duplicate: false,
      moves: entry.moves,
      connected: true,
      par: level.par,
      limit: null,
      recorded: true,
    };
  }
  return recorded;
}
