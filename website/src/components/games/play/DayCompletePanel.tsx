"use client";

import Link from "next/link";

import type { GridDay, GridDayProgress } from "@/lib/grid-play";

/**
 * Where the day stands once every board is won.
 *
 * The service records a win per level and keeps no "day finished" record, so this panel is the page's own summary
 * of verdicts it already holds — and it says that, rather than implying the platform stored a completion. It also
 * takes the place of the "Next level" button the last win used to leave behind: there is no level after ten, and
 * today's boards do not change until midnight UTC.
 */
export default function DayCompletePanel({
  day,
  progress,
  onReview,
  gameId,
}: {
  day: GridDay;
  progress: GridDayProgress;
  onReview: () => void;
  gameId: string;
}) {
  return (
    <section aria-labelledby="play-day" className="mt-6 border border-cyan-glow/40 bg-cyan-glow/[0.06] px-5 py-5">
      <p className="font-mono text-[10px] uppercase tracking-[0.2em] text-cyan-glow">Day complete</p>
      <h2
        id="play-day"
        className="mt-2 font-space-grotesk text-2xl font-bold uppercase leading-none tracking-tight text-platinum sm:text-3xl"
      >
        {progress.solved} of {progress.total} connected
      </h2>
      <p className="mt-3 max-w-2xl text-sm leading-6 text-platinum/80">
        The service replayed every level and recorded each win as you solved it: {progress.moves} moves across the{" "}
        {progress.total} boards, against a par of {progress.par}. No ULTRA was paid — this deployment keeps the game
        free.
      </p>

      <dl className="mt-4 grid gap-2 border border-platinum/10 bg-ink-black px-4 py-3 font-mono text-[11px] sm:grid-cols-3">
        <div>
          <dt className="text-platinum-muted">Day</dt>
          <dd className="mt-1 text-platinum/85">{day.date}</dd>
        </div>
        <div>
          <dt className="text-platinum-muted">Moves · par</dt>
          <dd className="mt-1 text-platinum/85">
            {progress.moves} · {progress.par}
          </dd>
        </div>
        <div>
          <dt className="text-platinum-muted">Next boards</dt>
          <dd className="mt-1 text-platinum/85">00:00 UTC</dd>
        </div>
      </dl>

      <div className="mt-4 flex flex-wrap items-center gap-3">
        <Link
          href={`/games/${gameId}`}
          className="inline-flex items-center gap-2 border border-cyan-glow bg-cyan-glow px-4 py-2.5 font-mono text-[11px] uppercase tracking-[0.16em] text-ink-black transition-opacity hover:opacity-90"
        >
          Back to the game
        </Link>
        <button
          type="button"
          onClick={onReview}
          className="inline-flex items-center gap-2 border border-platinum/15 px-4 py-2.5 font-mono text-[10px] uppercase tracking-[0.14em] text-platinum/70 transition-colors hover:border-cyan-glow/60 hover:text-cyan-glow"
        >
          Review the boards
        </button>
      </div>

      <p className="mt-3 font-mono text-[10px] leading-5 tracking-[0.12em] text-platinum-muted">
        New boards for this wallet at 00:00 UTC. Wins stay with the service; this page forgets today&apos;s verdicts
        when it closes.
      </p>
    </section>
  );
}
