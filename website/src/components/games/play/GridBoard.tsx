"use client";

import { useId } from "react";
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
 * this draws them. Clicking a turnable tile asks the page to record one quarter turn; whether the board is
 * connected is the service's answer, not this component's.
 *
 * Each arm is an SVG stroke from the tile's centre to the tile's own edge. The grid keeps a 4px gutter, so a route
 * reads as segments that line up across the gutter rather than as one unbroken stroke — a genuinely continuous
 * line would need a single SVG over the whole board, which this component does not have. Round caps and joins give
 * a bend its corner.
 *
 * Colours are the palette's tokens, never literals: `contrast-floor.test.ts` measures the floor against
 * `platinum-muted`, `cyan-glow` and `amber-300`, and a hex copied from a drawing stops tracking the token the
 * moment either one moves.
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
  // One gradient per board instance. A module-level id is duplicated the moment two boards render, and `url(#id)`
  // then resolves to the first definition — the second board would paint with the first board's gradient. `useId`
  // is per instance; its colons are legal in an id but awkward inside `url()`, so they are stripped here.
  const gradientId = `grid-flow-${useId().replace(/[^a-zA-Z0-9_-]/g, "")}`;

  return (
    <div
      role="group"
      aria-label={`Level ${level.level + 1} board, ${level.width} by ${level.height}`}
      className="grid gap-1 rounded-lg border border-platinum/15 bg-ink-black p-1"
      style={{ gridTemplateColumns: `repeat(${level.width}, minmax(0, 1fr))` }}
    >
      {/* One gradient for the whole board: userSpaceOnUse, because a horizontal stroke has a zero-height
          bounding box and an objectBoundingBox gradient would paint nothing on a straight run. */}
      <svg aria-hidden="true" className="pointer-events-none absolute h-0 w-0">
        <defs>
          <linearGradient id={gradientId} gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="100" y2="100">
            <stop offset="0%" style={{ stopColor: "var(--color-cyan-glow)" }} />
            <stop offset="55%" style={{ stopColor: "var(--color-platinum)" }} />
            <stop offset="100%" style={{ stopColor: "var(--color-cyan-glow)" }} />
          </linearGradient>
        </defs>
      </svg>

      {boardView(level, turns).map((cell) => {
        const turnable = cell.rotatable && !disabled;
        const kind = KIND_LABEL[cell.kind] ?? "tile";
        const label = cell.isSource ? "start" : cell.isTarget ? "target" : kind;
        const stroke = cell.isSource
          ? `url(#${gradientId})`
          : cell.isTarget
            ? "var(--color-amber-300)"
            : "var(--color-platinum-muted)";
        const glow = cell.isSource
          ? "drop-shadow(0 0 4px color-mix(in srgb, var(--color-cyan-glow) 55%, transparent))"
          : undefined;

        return (
          <button
            key={cell.index}
            type="button"
            disabled={!turnable}
            onClick={() => onTurn(cell.index)}
            aria-label={`Row ${cell.row}, column ${cell.column}: ${label}${turnable ? ", turn clockwise" : ", fixed"}`}
            className={[
              "group relative aspect-square w-full overflow-hidden rounded-[3px]",
              "border transition-colors duration-150",
              cell.isSource || cell.isTarget
                ? "border-cyan-glow/35 bg-cyan-glow/[0.04]"
                : "border-platinum/10 bg-platinum/[0.02]",
              turnable
                ? "cursor-pointer hover:border-cyan-glow/70 hover:bg-cyan-glow/10 focus:outline-none focus:ring-2 focus:ring-cyan-glow focus:ring-inset"
                : cell.kind === TILE_WALL
                  ? "cursor-default bg-ink-black"
                  : "cursor-default",
              disabled ? "opacity-90" : "",
            ].join(" ")}
          >
            <svg
              aria-hidden="true"
              viewBox="0 0 100 100"
              className="absolute inset-0 h-full w-full"
              style={glow ? { filter: glow } : undefined}
            >
              {cell.arms & OPEN_NORTH ? <Arm d="M50 50 V0" stroke={stroke} /> : null}
              {cell.arms & OPEN_SOUTH ? <Arm d="M50 50 V100" stroke={stroke} /> : null}
              {cell.arms & OPEN_EAST ? <Arm d="M50 50 H100" stroke={stroke} /> : null}
              {cell.arms & OPEN_WEST ? <Arm d="M50 50 H0" stroke={stroke} /> : null}
              {cell.isSource ? (
                <circle cx="50" cy="50" r="13" style={{ fill: "var(--color-cyan-glow)" }} />
              ) : null}
              {cell.isTarget ? (
                <circle
                  cx="50"
                  cy="50"
                  r="16"
                  fill="none"
                  strokeWidth="9"
                  style={{ stroke: "var(--color-amber-300)" }}
                />
              ) : null}
            </svg>
          </button>
        );
      })}
    </div>
  );
}

function Arm({ d, stroke }: { d: string; stroke: string }) {
  return (
    <path
      d={d}
      strokeWidth="14"
      strokeLinecap="round"
      strokeLinejoin="round"
      fill="none"
      // The stroke is a CSS value because it may be `url(#gradient)`, the target's amber, or the muted token —
      // and a CSS custom property in a presentation attribute is not portable across the browsers this site runs on.
      style={{ stroke }}
    />
  );
}
