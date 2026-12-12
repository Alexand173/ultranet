"use client";

import {
  OPEN_EAST,
  OPEN_NORTH,
  OPEN_SOUTH,
  OPEN_WEST,
  TILE_BEND,
  TILE_CROSS,
  TILE_STRAIGHT,
  TILE_TEE,
  TILE_TERMINAL,
  TILE_WALL,
  boardView,
  type GridLevel,
} from "@/lib/grid-play";

/**
 * One published board, drawn from the service's own numbers.
 *
 * The component decides nothing: `boardView` indexes the four open-side masks the service sent for each tile, and
 * this maps that to elements. Clicking a turnable tile asks the page to record one quarter turn; whether the board is
 * connected is the service's answer, not this component's.
 */

const KIND_LABEL: Record<number, string> = {
  [TILE_WALL]: "wall",
  [TILE_TERMINAL]: "terminal",
  [TILE_STRAIGHT]: "straight",
  [TILE_BEND]: "bend",
  [TILE_TEE]: "tee",
  [TILE_CROSS]: "cross",
};

interface GridBoardProps {
  level: GridLevel;
  turns: readonly number[];
  /** Applied to a tile the player turns; the page owns the move count. */
  onTurn: (index: number) => void;
  /** True while a submission is in flight, or after the level has been won. */
  disabled: boolean;
}

export default function GridBoard({ level, turns, onTurn, disabled }: GridBoardProps) {
  return (
    <div
      role="group"
      aria-label={`Level ${level.level + 1} board, ${level.width} by ${level.height}`}
      className="grid gap-1 border border-platinum/15 bg-ink-black p-1"
      style={{ gridTemplateColumns: `repeat(${level.width}, minmax(0, 1fr))` }}
    >
      {boardView(level, turns).map((cell) => {
        const turnable = cell.rotatable && !disabled;
        // Bars are decorative (`aria-hidden`), but the contrast guard reads the class, so the opaque token is used
        // rather than an alpha step that measures under AA.
        const tone = cell.isSource ? "text-cyan-glow" : cell.isTarget ? "text-amber-300" : "text-platinum-muted";
        const label = cell.isSource ? "start" : cell.isTarget ? "target" : KIND_LABEL[cell.kind] ?? "tile";

        return (
          <button
            key={cell.index}
            type="button"
            disabled={!turnable}
            onClick={() => onTurn(cell.index)}
            aria-label={`Row ${cell.row}, column ${cell.column}: ${label}${turnable ? ", turn clockwise" : ", fixed"}`}
            className={[
              "relative aspect-square w-full border transition-colors",
              cell.isSource || cell.isTarget ? "border-cyan-glow/40 bg-cyan-glow/5" : "border-platinum/10 bg-platinum/[0.02]",
              turnable
                ? "cursor-pointer hover:border-cyan-glow/70 hover:bg-cyan-glow/10 focus:outline-none focus:ring-2 focus:ring-cyan-glow focus:ring-inset"
                : cell.kind === TILE_WALL
                  ? "bg-ink-black"
                  : "cursor-default",
              disabled ? "opacity-90" : "",
            ].join(" ")}
          >
            {/* Each bar runs from its edge to the tile's centre, so the arms of one tile meet at the middle and
                a route reads as one line. Half-length bars stopped short of the centre, which made every tile
                look like disconnected fragments and hid whether the route the player was building connected. */}
            <Bar open={cell.arms & OPEN_NORTH} tone={tone} className="left-1/2 top-0 h-1/2 w-[14%] -translate-x-1/2" />
            <Bar open={cell.arms & OPEN_SOUTH} tone={tone} className="bottom-0 left-1/2 h-1/2 w-[14%] -translate-x-1/2" />
            <Bar open={cell.arms & OPEN_EAST} tone={tone} className="right-0 top-1/2 h-[14%] w-1/2 -translate-y-1/2" />
            <Bar open={cell.arms & OPEN_WEST} tone={tone} className="left-0 top-1/2 h-[14%] w-1/2 -translate-y-1/2" />
            {cell.isSource || cell.isTarget ? (
              <span
                aria-hidden="true"
                className={[
                  "absolute left-1/2 top-1/2 h-1.5 w-1.5 -translate-x-1/2 -translate-y-1/2 rounded-full",
                  cell.isSource ? "bg-cyan-glow" : "bg-amber-300",
                ].join(" ")}
              />
            ) : null}
          </button>
        );
      })}
    </div>
  );
}

function Bar({ open, tone, className }: { open: number; tone: string; className: string }) {
  if (!open) return null;
  return <span aria-hidden="true" className={`absolute bg-current ${tone} ${className}`} />;
}
