"use client";

import { useCallback, useMemo, useRef, useState } from "react";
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
  /** Every legal move from every square of the side to move — the list the marks are drawn from. */
  readonly moves: readonly Move[];
  readonly lastMove: Move | null;
  /** Whether the side to move is in check, which marks its king. */
  readonly inCheck: boolean;
  readonly disabled?: boolean;
  readonly onSquare: (square: number) => void;
}

export default function ChessBoard({
  position,
  selected,
  moves,
  lastMove,
  inCheck,
  disabled = false,
  onSquare,
}: ChessBoardProps) {
  const [focused, setFocused] = useState<number>(selected ?? 4);
  const buttons = useRef<(HTMLButtonElement | null)[]>([]);

  const targets = useMemo(() => {
    const map = new Map<number, number>();
    for (const move of moves) {
      if (selected !== null && move.from === selected) map.set(move.to, (map.get(move.to) ?? 0) + 1);
    }
    return map;
  }, [moves, selected]);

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
    <div className="flex gap-2">
      <div aria-hidden="true" className="grid w-4 grid-rows-8 pb-5 font-mono text-[10px] text-platinum-muted">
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
          className="grid grid-cols-8 border border-platinum/20"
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
                      targetCount={targets.get(square) ?? 0}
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

        <div aria-hidden="true" className="grid grid-cols-8 pt-1.5 font-mono text-[10px] text-platinum-muted">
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
  /** How many legal moves land here from the selected square; `0` when this square is not a destination. */
  readonly targetCount: number;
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
  targetCount,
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
  const isTarget = targetCount > 0;
  const touched = lastMove !== null && (lastMove.from === square || lastMove.to === square);
  const colour: Colour | null = pieceByte === 0 ? null : colourOf(pieceByte);

  const label = [
    squareName(square),
    colour === null ? "empty" : `${colour === WHITE ? "white" : "black"} ${PIECE_NAMES[kindOf(pieceByte)]}`,
    selected ? "selected" : null,
    isTarget ? `legal move${targetCount > 1 ? " (promotion)" : ""}` : null,
    checked ? "in check" : null,
  ]
    .filter(Boolean)
    .join(", ");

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
        "relative flex h-full w-full items-center justify-center transition-colors",
        light ? "bg-chess-light text-ink-black" : "bg-chess-dark text-platinum",
        disabled ? "cursor-not-allowed" : "cursor-pointer",
        "focus:outline-none focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-cyan-glow",
      ].join(" ")}
    >
      {touched ? <span aria-hidden="true" className="absolute inset-0 bg-cyan-glow/15" /> : null}
      {selected ? (
        <span aria-hidden="true" className="absolute inset-0 outline outline-2 -outline-offset-2 outline-cyan-glow" />
      ) : null}
      {checked ? (
        <span aria-hidden="true" className="absolute inset-0 outline outline-2 -outline-offset-2 outline-amber-300" />
      ) : null}
      {isTarget ? <TargetTicks /> : null}
      {pieceByte !== 0 ? (
        <span
          aria-hidden="true"
          className={[
            "relative select-none leading-none",
            "text-[clamp(1.35rem,4.4vw,2.85rem)]",
            colour === WHITE
              ? "text-platinum [text-shadow:0_0_2px_rgba(1,11,19,0.9),0_1px_0_rgba(1,11,19,0.9)]"
              : "text-ink-black [text-shadow:0_0_2px_rgba(242,243,244,0.65)]",
          ].join(" ")}
        >
          {PIECE_GLYPHS[kindOf(pieceByte)]}
        </span>
      ) : null}
    </button>
  );
}

/** Four chamfered corner marks: the destination is drawn as an opening, not as a dot every square shares. */
function TargetTicks() {
  return (
    <span aria-hidden="true" className="absolute inset-0">
      <span className="absolute left-1 top-1 h-2 w-2 border-l-2 border-t-2 border-cyan-glow" />
      <span className="absolute right-1 top-1 h-2 w-2 border-r-2 border-t-2 border-cyan-glow" />
      <span className="absolute bottom-1 left-1 h-2 w-2 border-b-2 border-l-2 border-cyan-glow" />
      <span className="absolute bottom-1 right-1 h-2 w-2 border-b-2 border-r-2 border-cyan-glow" />
    </span>
  );
}
