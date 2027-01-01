"use client";

import { BISHOP, KING, KNIGHT, PAWN, QUEEN, ROOK, WHITE, type Colour } from "@/lib/chess-rules";

/**
 * The six pieces, drawn rather than typed.
 *
 * A Unicode glyph is a font: its weight, its curves and its side bearings belong to whatever font the device picked,
 * so the same board looks different on every platform and never quite matches the interface around it. These are
 * shapes — a fixed geometry at any size, one silhouette per piece, both sides drawn from the same set and told apart
 * by body and contour.
 *
 * Every piece is built from the same vocabulary: a head, a body, and one wide base, on a 40-unit grid with the base
 * sitting at y≈33. That is what makes six different outlines read as one set rather than six drawings.
 *
 * The colours are the board's tokens, not values: bone and ink are the sides, and each carries the opposite tone as
 * its contour, so a bone piece still holds its edge on a bone square.
 */

/** Sits the piece's base on the square's optical centre, not on its edge: a glyph has no side bearing. */
const BASE = <rect x="9.4" y="27.4" width="21.2" height="6" rx="2.2" />;

const SHAPES: Readonly<Record<number, React.ReactNode>> = {
  [PAWN]: (
    <>
      <circle cx="20" cy="12.8" r="5.1" />
      <path d="M20 16.6c-3.9 2.9-5.9 6.6-5.9 11h11.8c0-4.4-2-8.1-5.9-11Z" />
      {BASE}
    </>
  ),
  [ROOK]: (
    <>
      {/* Three merlons, then a body that tapers into the base. */}
      <path d="M10.4 6.4h4.6v4h2.8v-4h4.4v4h2.8v-4h4.6v9.4H10.4Z" />
      <path d="M13.2 15.2h13.6l-1.6 12.4H14.8Z" />
      {BASE}
    </>
  ),
  [BISHOP]: (
    <>
      <path d="M20 4.6c3.9 3.8 6.2 7.9 6.2 11.8 0 3-2.7 5.2-6.2 5.2s-6.2-2.2-6.2-5.2c0-3.9 2.3-8 6.2-11.8Z" />
      <circle cx="20" cy="5.1" r="1.9" />
      <rect x="14.4" y="21.2" width="11.2" height="2.7" rx="1.2" />
      {BASE}
    </>
  ),
  [KNIGHT]: (
    <>
      {/* Muzzle to the left, ears to the right, one line down the mane: the three lines that name a knight. */}
      <path d="M27.9 33c1.2-5.6 1.1-10.7-.4-15.2-1.2-3.6-3.3-6-6.2-7.3l.9-4.1-3 2.1-2.3-2.9-1.1 4.6-3.6 1.5 2.3 2.4c-2.6 2.7-4.2 6.6-4.2 11.4v7.5Z" />
      <circle cx="22.4" cy="14.2" r="0.95" fill="none" strokeWidth="1.4" />
      {BASE}
    </>
  ),
  [QUEEN]: (
    <>
      {/* Five points, a crown band, and a body that narrows into the base. */}
      <circle cx="11.8" cy="7.2" r="1.7" />
      <circle cx="16.1" cy="6.2" r="1.7" />
      <circle cx="20" cy="5.6" r="1.9" />
      <circle cx="23.9" cy="6.2" r="1.7" />
      <circle cx="28.2" cy="7.2" r="1.7" />
      <path d="M10.8 9.4l2.6 8.9h13.2l2.6-8.9-4.7 4.4L20 7.8l-4.5 6-4.7-4.4Z" />
      <path d="M13.4 18.3h13.2l-1.2 9.1H14.6Z" />
      {BASE}
    </>
  ),
  [KING]: (
    <>
      {/* The cross is the one mark no other piece carries, so it is drawn first and largest. */}
      <rect x="18.2" y="3.2" width="3.6" height="10.4" rx="1.2" />
      <rect x="14.9" y="6.2" width="10.2" height="3.6" rx="1.2" />
      <path d="M12.2 18.6l1.8-4.6 3.1 3 2.9-4.4 2.9 4.4 3.1-3 1.8 4.6Z" />
      <path d="M13.4 17.8h13.2l-1.2 9.6H14.6Z" />
      {BASE}
    </>
  ),
};

export interface PieceProps {
  /** The piece kind, as `chess-rules` encodes it. */
  readonly kind: number;
  readonly colour: Colour;
}

export default function Piece({ kind, colour }: PieceProps) {
  const white = colour === WHITE;
  return (
    <svg
      viewBox="0 0 40 40"
      aria-hidden="true"
      focusable="false"
      className="relative h-[88%] w-[88%] select-none"
      fill={white ? "var(--color-piece-white)" : "var(--color-piece-black)"}
      stroke={white ? "var(--color-piece-white-edge)" : "var(--color-piece-black-edge)"}
      strokeWidth={1.7}
      strokeLinejoin="round"
      strokeLinecap="round"
    >
      {SHAPES[kind] ?? null}
    </svg>
  );
}
