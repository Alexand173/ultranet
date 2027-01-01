"use client";

import Image from "next/image";

import { coverSeed } from "@/lib/games";
import type { GameSummary } from "@/lib/games.types";

/**
 * A cover for a game that has not supplied artwork.
 *
 * The catalog contract carries no image URL, so this draws one instead of borrowing a screenshot that
 * would pretend to be the game. Everything is derived from the game id and its genre: the same game always
 * gets the same cover, two games never share one by accident, and the motif says which shelf the game is
 * on rather than inventing a scene. It is deliberately abstract — no invented characters, maps or HUDs.
 *
 * It is SVG, so it costs no request, scales to any slot, and cannot shift layout while loading.
 */

type Motif = "cells" | "playfield" | "course" | "shards" | "lattice" | "arcs" | "planes" | "bubbles" | "dither";

/** Genre to motif: the shelf is legible from the artwork, and stays stable when a game is re-categorised. */
function motifFor(category: string): Motif {
  switch (category) {
    case "puzzle":
      return "cells";
    case "board":
      return "playfield";
    case "racing":
      return "course";
    case "action":
      return "shards";
    case "strategy":
      return "lattice";
    case "sports":
      return "arcs";
    case "card":
      return "planes";
    case "casual":
      return "bubbles";
    default:
      return "dither";
  }
}

/**
 * Six hues inside the site's cool range: cyan through violet, plus two warm accents for variety. The seed
 * picks one and shifts it a little; the genre never does, so a shelf is not identified by its colour.
 */
const HUES = [184, 265, 206, 320, 158, 288];

interface Palette {
  hue: number;
  accent: string;
  glow: string;
  angle: number;
  offset: number;
}

function paletteFor(seed: number): Palette {
  // Spread over separate bits of the hash, so two ids that differ in one character do not land on the same
  // hue and the same offset.
  const hue = (HUES[(seed >>> 5) % HUES.length] + ((seed >>> 17) % 17)) % 360;
  return {
    hue,
    accent: `hsl(${hue} 92% 60%)`,
    glow: `hsl(${hue} 88% 42%)`,
    angle: (seed >>> 3) % 360,
    offset: (seed >>> 8) % 100,
  };
}

function SeedPattern({ motif, palette }: { motif: Motif; palette: Palette }) {
  const { offset } = palette;
  const stroke = "rgba(242,243,244,0.30)";
  const faint = "rgba(242,243,244,0.14)";
  const accent = palette.accent;

  switch (motif) {
    case "cells":
      // Interlocking cells: a puzzle is a filled grid, not a picture.
      return (
        <>
          {Array.from({ length: 7 }, (_, row) =>
            Array.from({ length: 13 }, (_, column) => {
              const filled = (row * 13 + column * 7 + offset) % 5 === 0;
              return (
                <rect
                  key={`${row}-${column}`}
                  x={60 + column * 88}
                  y={40 + row * 78}
                  width={74}
                  height={64}
                  fill={filled ? accent : "none"}
                  fillOpacity={filled ? 0.22 : 0}
                  stroke={filled ? accent : stroke}
                  strokeOpacity={filled ? 0.55 : 1}
                  strokeWidth={1.4}
                />
              );
            }),
          )}
        </>
      );
    case "playfield":
      // A board: a bounded field with one diagonal and the pieces' points marked.
      return (
        <>
          <rect x={90} y={40} width={1020} height={520} fill="none" stroke={stroke} strokeWidth={1.4} />
          {Array.from({ length: 7 }, (_, index) => (
            <line key={`v${index}`} x1={90 + (index + 1) * 127.5} y1={40} x2={90 + (index + 1) * 127.5} y2={560} stroke={faint} strokeWidth={1} />
          ))}
          {Array.from({ length: 6 }, (_, index) => (
            <line key={`h${index}`} x1={90} y1={40 + (index + 1) * 74.3} x2={1110} y2={40 + (index + 1) * 74.3} stroke={faint} strokeWidth={1} />
          ))}
          <path d="M90 560 L1110 40" stroke={accent} strokeOpacity={0.5} strokeWidth={2.2} />
          <circle cx={90 + ((offset % 7) + 1) * 127.5} cy={40 + ((offset % 5) + 1) * 74.3} r={16} fill={accent} fillOpacity={0.75} />
        </>
      );
    case "course":
      // A course: lanes converging on a vanishing point, which is what speed looks like from above.
      return (
        <>
          {Array.from({ length: 9 }, (_, index) => {
            const startX = 120 + index * 120;
            return <line key={index} x1={startX} y1={580} x2={560 + index * 12} y2={60} stroke={index % 2 === 0 ? accent : stroke} strokeOpacity={index % 2 === 0 ? 0.42 : 0.9} strokeWidth={index % 2 === 0 ? 2.4 : 1.2} />;
          })}
          <circle cx={620} cy={70} r={26} fill="none" stroke={accent} strokeOpacity={0.6} strokeWidth={2} />
        </>
      );
    case "shards":
      // Action: angular shards from one focus. No explosion, no fire — just direction.
      return (
        <>
          {Array.from({ length: 11 }, (_, index) => {
            const angle = ((index * 33 + offset) % 360) * (Math.PI / 180);
            const inner = 110 + (index % 3) * 26;
            const outer = inner + 250 + (index % 4) * 40;
            return (
              <line
                key={index}
                x1={600 + Math.cos(angle) * inner}
                y1={300 + Math.sin(angle) * inner * 0.55}
                x2={600 + Math.cos(angle) * outer}
                y2={300 + Math.sin(angle) * outer * 0.55}
                stroke={index % 3 === 0 ? accent : stroke}
                strokeOpacity={index % 3 === 0 ? 0.55 : 1}
                strokeWidth={index % 3 === 0 ? 4 : 1.6}
              />
            );
          })}
          <circle cx={600} cy={300} r={56} fill="none" stroke={accent} strokeOpacity={0.5} strokeWidth={2} />
        </>
      );
    case "lattice":
      // Strategy: nodes and the edges between them.
      return (
        <>
          {Array.from({ length: 5 }, (_, row) =>
            Array.from({ length: 9 }, (_, column) => {
              const x = 120 + column * 130;
              const y = 90 + row * 105;
              return (
                <g key={`${row}-${column}`}>
                  <circle cx={x} cy={y} r={5} fill={accent} fillOpacity={0.7} />
                  {column < 8 ? <line x1={x} y1={y} x2={x + 130} y2={y + (row % 2 === 0 ? 30 : -30)} stroke={faint} strokeWidth={1} /> : null}
                  {row < 4 ? <line x1={x} y1={y} x2={x + 65} y2={y + 105} stroke={faint} strokeWidth={1} /> : null}
                </g>
              );
            }),
          )}
        </>
      );
    case "arcs":
      // Sport: field markings, concentric and off-centre.
      return (
        <>
          {Array.from({ length: 5 }, (_, index) => (
            <circle
              key={index}
              cx={860}
              cy={300}
              r={80 + index * 68}
              fill="none"
              stroke={index === 0 ? accent : stroke}
              strokeOpacity={index === 0 ? 0.6 : 0.45}
              strokeWidth={index === 0 ? 2.6 : 1.2}
              strokeDasharray={index % 2 === 0 ? "none" : "14 10"}
            />
          ))}
          <line x1={0} y1={300} x2={1200} y2={300} stroke={faint} strokeWidth={1.4} />
        </>
      );
    case "planes":
      // Cards: overlapping planes, each offset by the seed.
      return (
        <>
          {Array.from({ length: 5 }, (_, index) => (
            <rect
              key={index}
              x={300 + index * 74 + (offset % 20)}
              y={130 - index * 16}
              width={196}
              height={330}
              rx={10}
              fill="none"
              stroke={index === 4 ? accent : stroke}
              strokeOpacity={index === 4 ? 0.6 : 0.7}
              strokeWidth={index === 4 ? 2.6 : 1.4}
              transform={`rotate(${-8 + index * 3} ${398 + index * 74} ${295})`}
            />
          ))}
        </>
      );
    case "bubbles":
      // Casuals: soft repeated circles, never overlapping the title.
      return (
        <>
          {Array.from({ length: 14 }, (_, index) => {
            const x = 120 + ((index * 197 + offset * 7) % 1000);
            const y = 80 + ((index * 137 + offset * 3) % 440);
            const r = 26 + ((index * 31 + offset) % 54);
            return <circle key={index} cx={x} cy={y} r={r} fill={index % 4 === 0 ? accent : stroke} fillOpacity={index % 4 === 0 ? 0.12 : 0.05} stroke={index % 4 === 0 ? accent : faint} strokeOpacity={index % 4 === 0 ? 0.4 : 1} strokeWidth={1.2} />;
          })}
        </>
      );
    default:
      // Anything the closed set does not name: a dithered field, which reads as "no motif yet" honestly.
      return (
        <>
          {Array.from({ length: 240 }, (_, index) => {
            const column = index % 24;
            const row = Math.floor(index / 24);
            const lit = (index * 7 + offset) % 5 < 2;
            return <rect key={index} x={80 + column * 44} y={60 + row * 46} width={26} height={26} fill={lit ? accent : stroke} fillOpacity={lit ? 0.35 : 0.12} />;
          })}
        </>
      );
  }
}

/**
 * The artwork the two built-in games ship, by catalog listing id.
 *
 * The catalog contract carries no image URL, which is why everything below is drawn rather than sourced. These two
 * are the exception and they are not exceptions in kind: the product ships the games, so it ships a picture of them.
 * A real scene is what a player sees first, and an abstract motif for the two games on the front page read as "no
 * artwork yet" — which is exactly what it was.
 */
const BUILTIN_ART: Readonly<Record<string, string>> = {
  /** UltraChess listing — `identity::CHESS_LISTING_ID`. */
  "3ad5f0381149fa50cf608fa87c4e5b48": "/games/ultra-chess.jpg",
  /** UltraGrid listing — `identity::GRID_LISTING_ID`. */
  "b32ac38661adf4ef7ed5c39213a03af1": "/games/ultra-grid.jpg",
};

interface GameCoverProps {
  game: Pick<GameSummary, "gameId" | "name" | "category">;
  /** `hero` fills a banner; `card` fills a 16:9 well; `thumb` fills the small rail slots. */
  size?: "hero" | "card" | "thumb";
  className?: string;
}

export default function GameCover({ game, size = "card", className = "" }: GameCoverProps) {
  const art = BUILTIN_ART[game.gameId];
  if (art) {
    return (
      <div className={`relative overflow-hidden bg-ink-black ${className}`}>
        <Image
          src={art}
          alt=""
          aria-hidden="true"
          fill
          sizes="(max-width: 640px) 100vw, 640px"
          className="object-cover"
        />
        {/* The same scrim the drawn covers carry, so a title laid over the hero stays legible on a photograph. */}
        {size !== "thumb" ? (
          <span
            aria-hidden="true"
            className="absolute inset-x-0 bottom-0 h-2/5 bg-gradient-to-t from-ink-black/90 to-transparent"
          />
        ) : null}
      </div>
    );
  }

  const seed = coverSeed(game.gameId);
  const palette = paletteFor(seed);
  const motif = motifFor(game.category);
  // A gradient id per instance: two covers on one page must not share a definition and repaint each other.
  const gradientId = `cover-${game.gameId.slice(0, 8)}-${size}`;

  return (
    <div className={`relative overflow-hidden bg-ink-black ${className}`}>
      <svg
        viewBox="0 0 1200 600"
        preserveAspectRatio="xMidYMid slice"
        className="h-full w-full"
        aria-hidden="true"
        focusable="false"
      >
        <defs>
          <linearGradient id={gradientId} x1="0" y1="0" x2="1" y2="1" gradientTransform={`rotate(${palette.angle * 0.25} 0.5 0.5)`}>
            <stop offset="0%" stopColor={`hsl(${palette.hue} 70% 12%)`} />
            <stop offset="55%" stopColor="#010B13" />
            <stop offset="100%" stopColor={`hsl(${(palette.hue + 40) % 360} 78% 16%)`} />
          </linearGradient>
          <radialGradient id={`${gradientId}-focus`} cx={`${30 + (seed % 40)}%`} cy={`${25 + (seed % 30)}%`} r="70%">
            <stop offset="0%" stopColor={palette.glow} stopOpacity="0.55" />
            <stop offset="100%" stopColor={palette.glow} stopOpacity="0" />
          </radialGradient>
        </defs>
        <rect width="1200" height="600" fill={`url(#${gradientId})`} />
        <rect width="1200" height="600" fill={`url(#${gradientId}-focus)`} />
        <g>{SeedPattern({ motif, palette })}</g>
        <rect width="1200" height="600" fill="none" stroke={palette.accent} strokeOpacity="0.18" strokeWidth="2" />
        <line
          x1={0}
          y1={600}
          x2={1200}
          y2={0}
          stroke={palette.accent}
          strokeOpacity="0.10"
          strokeWidth="1"
        />
        {/* A fixed scrim under the text region: the title is always legible, whatever the motif did. */}
        {size !== "thumb" ? <rect x="0" y="380" width="1200" height="220" fill="#010B13" fillOpacity="0.35" /> : null}
      </svg>
    </div>
  );
}
