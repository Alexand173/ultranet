"use client";

import Link from "next/link";
import ChessPvp from "@/components/games/play/ChessPvp";

/**
 * The standalone match page: the same surface the chess page swaps in, with its own address so a code can be shared
 * as a link to the game rather than to one board.
 */
export default function ChessPvpPage({ gameId }: { readonly gameId: string }) {
  return (
    <div className="mx-auto w-full max-w-6xl px-4 pb-24 pt-24 sm:px-6 sm:pt-28">
      <div className="mb-8 border-b border-platinum/15 pb-6">
        <p className="font-mono text-[10px] uppercase tracking-[0.16em] text-cyan-glow">Ultra Chess · two players</p>
        <h1 className="mt-3 font-space-grotesk text-3xl font-bold uppercase tracking-tight text-platinum sm:text-4xl">
          Play a person
        </h1>
        <p className="mt-3 max-w-2xl text-sm leading-7 text-platinum/60">
          Create a match and send the code, or join one you were given. Both wallets stake 100 base units, every move is
          signed, and the service keeps the transcript — a game made here can be finished on the phone.
        </p>
        <Link
          href={`/games/${encodeURIComponent(gameId)}/play`}
          className="mt-4 inline-block font-mono text-[10px] uppercase tracking-[0.14em] text-platinum-muted transition-colors hover:text-cyan-glow"
        >
          ← The solo board
        </Link>
      </div>
      <ChessPvp gameId={gameId} onLeave={() => undefined} />
    </div>
  );
}
