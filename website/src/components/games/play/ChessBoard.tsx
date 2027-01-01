"use client";

import { useCallback, useMemo, useRef, useState } from "react";
import { targetKinds, type TargetKind } from "@/lib/chess-ui";
import {
  BISHOP,
  colourOf,
  KING,
  kindOf,
  KNIGHT,
  PAWN,
  QUEEN,
  ROOK,
  squareName,
  WHITE,
  type Colour,
  type Move,
  type Position,
} from "@/lib/chess-rules";

/**
 * The board, and nothing else.
 *
 * It draws a position, marks the square a player has picked and the squares that square may legally reach, and
 * reports the square that was pressed. Every rule lives in `chess-rules.ts`; this component has no opinion about
 * what is legal, so a board and the referee cannot disagree — the move list it marks *is* the referee's list.
 *
 * Squares are buttons, not divs: a player who cannot use a mouse can still play, with arrow keys moving between
 * squares and Enter or Space committing. The whole board is one `grid`, so a screen reader announces the file and
 * rank of the cell rather than a run of anonymous tiles.
 *
 * Two inks, and they never mix:
 *
 * * The **plate** is pieces and nothing else — 64 squares in two tones, no state drawn into them permanently.
 * * The **ink layer** is every mark: selection, destinations, the last move, check, a compelled capture.
 *
 * A piece's side is double-encoded, which is what makes the board readable at phone size: White is drawn from the
 * outline glyph set in bone with an ink contour, Black from the solid set in ink with a bone contour. The shapes
 * differ, the fills differ, and neither depends on the square underneath.
 *
 * | state | mark | colour |
 * | --- | --- | --- |
 * | selected | frame plus a wash | cyan — what the player is doing |
 * | a quiet destination | filled disc | cyan |
 * | a capture | ring around the piece | violet — something to take |
 * | the last move | tape under both squares | cyan, drawn as a line rather than two tinted tiles |
 * | check | frame plus a wash under the king | amber — the rules speaking |
 * | a compelled capture | hatch, dashed frame, struck cross | amber |
 */

/**
 * One silhouette per piece, drawn solid.
 *
 * A hollow outline glyph reads as an empty square at phone size, and the board has to answer "whose piece is this"
 * before anything else. So both sides share this set and the side is carried by fill and contour: bone body with an
 * ink edge, ink body with a bone edge. Two solid inks, never one outline and one solid.
 */
const PIECE_GLYPHS: Readonly<Record<number, string>> = {
  [PAWN]: "♟",
  [KNIGHT]: "♞",
  [BISHOP]: "♝",
  [ROOK]: "♜",
  [QUEEN]: "♛",
  [KING]: "♚",
};

const PIECE_NAMES: Readonly<Record<number, string>> = {
  [PAWN]: "pawn",
  [KNIGHT]: "knight",
  [BISHOP]: "bishop",
  [ROOK]: "rook",
  [QUEEN]: "queen",
  [KING]: "king",
};

const FILES = ["a", "b", "c", "d", "e", "f", "g", "h"] as const;
const RANKS = [8, 7, 6, 5, 4, 3, 2, 1] as const;

export interface ChessBoardProps {
  readonly position: Position;
  /** The square whose legal destinations are being shown, or `null`. */
  readonly selected: number | null;
  /**
   * The moves the page offers — already filtered to the ones the referee would accept, so in Anti-Chess a move that
   * skips a capture is not in here and cannot be marked.
   */
  readonly moves: readonly Move[];
  readonly lastMove: Move | null;
  /** Whether the side to move is in check, which marks its king. */
  readonly inCheck: boolean;
  /**
   * Whether the ruleset is forcing a capture right now.
   *
   * The board draws a forced destination with a mark no other state uses, because "you may take" and "you must take"
   * are the same move in a different game, and a player who cannot tell them apart cannot play the second one.
   */
  readonly forced?: boolean;
  readonly disabled?: boolean;
  readonly onSquare: (square: number) => void;
}

export default function ChessBoard({
  position,
  selected,
  moves,
  lastMove,
  inCheck,
  forced = false,
  disabled = false,
  onSquare,
}: ChessBoardProps) {
  const [focused, setFocused] = useState<number>(selected ?? 4);
  const buttons = useRef<(HTMLButtonElement | null)[]>([]);

  const targets = useMemo(
    () => targetKinds(position, moves, selected),
    [position, moves, selected],
  );

  const checkedKing = useMemo(() => {
    if (!inCheck) return null;
    const kingPiece = (position.sideToMove << 3) | KING;
    const square = position.squares.indexOf(kingPiece);
    return square >= 0 ? square : null;
  }, [inCheck, position]);

  const moveFocus = useCallback((square: number, deltaFile: number, deltaRank: number) => {
    const file = (square & 7) + deltaFile;
    const rank = (square >> 3) + deltaRank;
    if (file < 0 || file > 7 || rank < 0 || rank > 7) return;
    const next = rank * 8 + file;
    setFocused(next);
    buttons.current[next]?.focus();
  }, []);

  return (
    <div className="flex w-full gap-1.5 sm:gap-2">
      <div
        aria-hidden="true"
        className="grid w-4 grid-rows-8 pb-[1.375rem] font-mono text-[10px] tracking-[0.06em] text-platinum-muted"
      >
        {RANKS.map((rank) => (
          <span key={rank} className="flex items-center justify-end pr-0.5">
            {rank}
          </span>
        ))}
      </div>

      <div className="min-w-0 flex-1">
        <div
          role="grid"
          aria-label="Chess board"
          aria-rowcount={8}
          aria-colcount={8}
          className="grid grid-cols-8 overflow-hidden rounded-xl border border-platinum/20 ring-1 ring-inset ring-ink-black/50"
        >
          {RANKS.map((rank) => (
            <div key={rank} role="row" className="contents">
              {FILES.map((file, fileIndex) => {
                // Displayed top to bottom as ranks 8..1; the rules number squares from a1, so rank 8 is 56..63.
                const square = (rank - 1) * 8 + fileIndex;
                return (
                  <div key={file} role="gridcell" className="relative aspect-square">
                    <SquareButton
                      square={square}
                      position={position}
                      selected={selected === square}
                      target={targets.get(square) ?? null}
                      forced={forced}
                      lastMove={lastMove}
                      checked={checkedKing === square}
                      disabled={disabled}
                      tabIndex={focused === square ? 0 : -1}
                      onFocus={() => setFocused(square)}
                      onPress={() => onSquare(square)}
                      onArrow={moveFocus}
                      register={(element) => {
                        buttons.current[square] = element;
                      }}
                    />
                  </div>
                );
              })}
            </div>
          ))}
        </div>

        <div
          aria-hidden="true"
          className="grid grid-cols-8 pt-1.5 font-mono text-[10px] tracking-[0.06em] text-platinum-muted"
        >
          {FILES.map((file) => (
            <span key={file} className="text-center">
              {file}
            </span>
          ))}
        </div>
      </div>
    </div>
  );
}

interface SquareButtonProps {
  readonly square: number;
  readonly position: Position;
  readonly selected: boolean;
  /** What a move from the selected square would do here, or `null` when this square is not a destination. */
  readonly target: TargetKind | null;
  /** Whether a capture is compulsory, which turns a capture destination into the board's one hazard mark. */
  readonly forced: boolean;
  readonly lastMove: Move | null;
  readonly checked: boolean;
  readonly disabled: boolean;
  readonly tabIndex: number;
  readonly onFocus: () => void;
  readonly onPress: () => void;
  readonly onArrow: (square: number, deltaFile: number, deltaRank: number) => void;
  readonly register: (element: HTMLButtonElement | null) => void;
}

function SquareButton({
  square,
  position,
  selected,
  target,
  forced,
  lastMove,
  checked,
  disabled,
  tabIndex,
  onFocus,
  onPress,
  onArrow,
  register,
}: SquareButtonProps) {
  const pieceByte = position.squares[square];
  const light = ((square >> 3) + (square & 7)) % 2 === 1;
  const isTarget = target !== null;
  // A capture the ruleset forces is its own state, not a legal move with a different tint.
  const hazard = isTarget && forced && target === "capture";
  const touched = lastMove !== null && (lastMove.from === square || lastMove.to === square);
  const colour: Colour | null = pieceByte === 0 ? null : colourOf(pieceByte);

  const label = [
    squareName(square),
    colour === null ? "empty" : `${colour === WHITE ? "white" : "black"} ${PIECE_NAMES[kindOf(pieceByte)]}`,
    selected ? "selected" : null,
    hazard ? "must take" : isTarget ? "legal move" : null,
    checked ? "in check" : null,
  ]
    .filter(Boolean)
    .join(", ");

  // The last move is drawn as a tape along the square's inner edge: a line under the pieces reads as a direction,
  // where a tint on both squares reads as two unrelated tiles.
  const tapeOnTop = lastMove !== null && lastMove.to === square;

  return (
    <button
      type="button"
      ref={register}
      data-square={squareName(square)}
      aria-label={label}
      aria-pressed={selected}
      tabIndex={tabIndex}
      disabled={disabled}
      onFocus={onFocus}
      onClick={onPress}
      onKeyDown={(event) => {
        // Ranks are drawn 8 at the top, so "up" is a higher rank — the square index grows towards the top edge.
        if (event.key === "ArrowLeft") onArrow(square, -1, 0);
        else if (event.key === "ArrowRight") onArrow(square, 1, 0);
        else if (event.key === "ArrowUp") onArrow(square, 0, 1);
        else if (event.key === "ArrowDown") onArrow(square, 0, -1);
        else return;
        event.preventDefault();
      }}
      className={[
        "relative flex h-full w-full items-center justify-center transition-colors duration-150",
        light ? "bg-chess-light" : "bg-chess-dark",
        disabled ? "cursor-not-allowed" : "cursor-pointer",
        "focus:outline-none focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-board-action",
      ].join(" ")}
    >
      {/* The last move's tape, under every other mark: it is history, not an instruction. */}
      {touched ? (
        <span
          aria-hidden="true"
          className={[
            "absolute inset-x-0 bg-board-action/70",
            tapeOnTop ? "bottom-0 h-[2px]" : "top-0 h-[2px]",
          ].join(" ")}
        />
      ) : null}
      {selected ? (
        <span aria-hidden="true" className="absolute inset-0 bg-board-action/12 ring-2 ring-inset ring-board-action" />
      ) : null}
      {checked ? (
        <span
          aria-hidden="true"
          className="absolute inset-0 bg-[radial-gradient(circle_at_center,rgba(252,211,77,0.34),transparent_72%)] ring-2 ring-inset ring-board-alert"
        />
      ) : null}
      {hazard ? <HazardMark /> : isTarget ? <TargetMark capture={target === "capture"} /> : null}
      {pieceByte !== 0 ? (
        <span
          aria-hidden="true"
          className={[
            "relative select-none leading-none",
            "text-[clamp(1.85rem,5.3vw,3.3rem)]",
            colour === WHITE
              ? "text-piece-white [-webkit-text-stroke:1.6px_var(--color-piece-white-edge)]"
              : "text-piece-black [-webkit-text-stroke:1.4px_var(--color-piece-black-edge)]",
          ].join(" ")}
        >
          {PIECE_GLYPHS[kindOf(pieceByte)]}
        </span>
      ) : null}
    </button>
  );
}

/**
 * A destination: a cyan disc where the square is empty, a violet ring where a piece stands on it.
 *
 * Two shapes and two hues, so "you may move here" and "you may take this" are never told apart by brightness alone —
 * which on a coloured plate is the one difference a phone in daylight loses first.
 */
function TargetMark({ capture }: { readonly capture: boolean }) {
  if (capture) {
    return (
      <span
        aria-hidden="true"
        className="absolute inset-[6%] rounded-full ring-2 ring-board-capture"
      />
    );
  }
  return (
    <span aria-hidden="true" className="absolute flex h-full w-full items-center justify-center">
      <span className="h-[22%] w-[22%] rounded-full bg-board-action" />
    </span>
  );
}

/**
 * A destination the ruleset forces you to take.
 *
 * Three signals, and none of them is shared with the other two states: the board's only hatch, its only dashed
 * frame, and a struck cross. "You may take this" and "you must take this" are the same move in two different games,
 * so a tint would have been the one thing that could not carry the difference.
 */
function HazardMark() {
  return (
    <span aria-hidden="true" className="absolute inset-0">
      <span className="absolute inset-0 bg-[repeating-linear-gradient(45deg,transparent_0px,transparent_4px,rgba(252,211,77,0.30)_4px,rgba(252,211,77,0.30)_5px)]" />
      <span className="absolute inset-[2px] rounded-sm border-2 border-dashed border-board-alert" />
      {/* On a chip, not a glyph: an × struck in amber over a dark square is the least legible of the three marks,
          and the one that has to be read at a glance. */}
      <span className="absolute right-0.5 top-0.5 flex h-4 w-4 items-center justify-center rounded-sm bg-board-alert font-mono text-[13px] font-bold leading-none text-ink-black">
        ×
      </span>
    </span>
  );
}
