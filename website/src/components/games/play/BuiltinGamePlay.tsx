"use client";

import Link from "next/link";
import { useCallback, useEffect, useMemo, useState } from "react";
import { ArrowLeft, Check, Loader2, Lock, RotateCcw, ShieldAlert, ShieldCheck, Send } from "lucide-react";
import { useWalletSession } from "@/components/wallet/WalletSessionProvider";
import ChessPlay from "@/components/games/play/ChessPlay";
import DayCompletePanel from "@/components/games/play/DayCompletePanel";
import GridBoard from "@/components/games/play/GridBoard";
import { fetchAccount } from "@/lib/api";
import {
  builtinGameForCatalogId,
  prizeState,
  runtimePath,
  statusRowFor,
  type PrizeState,
} from "@/lib/builtin-games";
import { providerSigner } from "@/lib/games-admin-signing";
import { fetchVerifierVersions, latestVerifier } from "@/lib/games-portal";
import {
  EXAMPLE_LEVEL,
  buildAnswerRequest,
  dayProgress,
  freshTurns,
  movesFor,
  parseGridDay,
  recordedVerdicts,
  rotate,
  verdictFromResponse,
  type GridDay,
  type GridVerdict,
} from "@/lib/grid-play";
import { requestGamesChallenge, verifyGamesChallenge, type GamesSession } from "@/lib/games-session";
import { gamesGet, gamesPost, isGamesApiError } from "@/lib/games-transport";

/**
 * The play route for a game this site runs, whichever board that game has.
 *
 * The built-in games share nothing but the route they are reached by: UltraGrid plays a published day board, Ultra
 * Chess plays the two modes the service judges. So the lookup decides which screen renders, and an id this site
 * does not run falls through to the Grid board's own not-played case exactly as before. The dispatcher adds a game;
 * it changes nothing about the one that was already here.
 */
export default function BuiltinGamePlay({ gameId }: { gameId: string }) {
  const builtin = builtinGameForCatalogId(gameId);
  if (builtin?.internal === "chess") return <ChessPlay gameId={gameId} />;
  return <GridBoardPlay gameId={gameId} />;
}

/**
 * The play page for a game this site runs.
 *
 * What is here: the board the service published, the turns the player applies to it, and the answer as the service
 * takes it. What is not here: any rule. A tile shows the open sides the service sent for that quarter turn, and
 * whether the board is connected is decided by `POST /api/games/grid/answers` — this page reports that verdict and
 * cannot produce one.
 *
 * The session is minted here rather than on the game page because a token lives in memory and cannot cross a route:
 * `PLAY` sends an unlocked wallet here, and this page proves it with the same challenge the rest of the site uses.
 */
function GridBoardPlay({ gameId }: { gameId: string }) {
  const { walletAddress, sessionState, localProvider } = useWalletSession();
  const [session, setSession] = useState<GamesSession | null>(null);
  const [day, setDay] = useState<GridDay | null>(null);
  const [turns, setTurns] = useState<number[][]>([]);
  const [selected, setSelected] = useState(0);
  const [verdicts, setVerdicts] = useState<Record<number, GridVerdict>>({});
  /** Looking at the boards again after the day is done; viewing is allowed, playing is not. */
  const [reviewing, setReviewing] = useState(false);
  const [busy, setBusy] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [submitError, setSubmitError] = useState<string | null>(null);

  const signer = useMemo(() => (localProvider ? providerSigner(localProvider) : null), [localProvider]);
  const builtin = builtinGameForCatalogId(gameId);
  const unlocked = sessionState === "unlocked";

  /**
   * The registry's own answer about this game's module.
   *
   * The strip under the title used to state "verifier not approved" as fixed text, which said the same thing
   * whatever the registry held. It is read from `GET /api/games/verifiers/{registry id}` instead: a warning that
   * cannot go away is not information, and one that never appears would be worse.
   */
  const [verifier, setVerifier] = useState<
    { status: string; moduleHash: string } | null | undefined
  >(undefined);

  /**
   * Whether this game is paying, from the service's own status line.
   *
   * A registry approval answers a different question, and for a game judged by the engine compiled into the service
   * there is no module to approve. Deciding the strip from the registry alone made UltraGrid read "Prizes not enabled
   * yet" while its pool was paying out of the same record.
   */
  const [prize, setPrize] = useState<PrizeState | undefined>(undefined);

  /**
   * Whether this wallet exists on the chain: a balance or a nonce, which is the rule the service applies before it
   * pays (`rules.rs::completion_gate`). Null while unknown — the warning must not appear on a guess.
   */
  const [onChain, setOnChain] = useState<boolean | null>(null);

  useEffect(() => {
    if (!builtin) return;
    let live = true;
    gamesGet("/api/games/status")
      .then((payload) => {
        if (!live) return;
        const row = statusRowFor(payload, builtin.internal, builtin.chainId);
        setPrize(prizeState(row, verifier?.status === "approved" ? verifier.moduleHash : null));
      })
      .catch(() => {
        if (live) setPrize(prizeState(null, null));
      });
    return () => {
      live = false;
    };
  }, [builtin, verifier]);

  useEffect(() => {
    if (!walletAddress) {
      setOnChain(null);
      return;
    }
    let live = true;
    fetchAccount(walletAddress)
      .then((account) => {
        if (live) setOnChain(account.balanceBaseUnits > 0 || account.nonce > 0);
      })
      .catch(() => {
        if (live) setOnChain(null);
      });
    return () => {
      live = false;
    };
  }, [walletAddress]);

  /** The live session, minted with the site's existing challenge when this page does not already hold one. */
  const ensureSession = useCallback(async (): Promise<GamesSession> => {
    if (session && walletAddress && session.address.toLowerCase() === walletAddress.toLowerCase()) return session;
    if (!signer || !walletAddress) {
      throw new Error("Unlock the browser wallet first. The session is signed with its key.");
    }
    const challenge = await requestGamesChallenge(walletAddress);
    const live = await verifyGamesChallenge(challenge, signer);
    setSession(live);
    return live;
  }, [session, signer, walletAddress]);

  useEffect(() => {
    if (!builtin) return;
    let live = true;
    fetchVerifierVersions(builtin.registryGameId)
      .then((versions) => {
        if (!live) return;
        // The service does not promise an order, and an approval applies to the highest version — the same rule
        // the portal's step 8 and step 9 use. Taking `versions[0]` showed a revoked v1 beside an approved v2.
        const latest = latestVerifier(versions);
        setVerifier(latest ? { status: latest.status, moduleHash: latest.moduleHash } : null);
      })
      .catch(() => {
        if (live) setVerifier(null);
      });
    return () => {
      live = false;
    };
  }, [builtin]);

  const reasonOf = (problem: unknown, fallback: string): string =>
    isGamesApiError(problem)
      ? problem.message
      : problem instanceof Error
        ? problem.message
        : fallback;

  const load = useCallback(() => {
    if (!builtin) return;
    setBusy(true);
    setError(null);
    void (async () => {
      try {
        const live = await ensureSession();
        const payload = await gamesGet(`/api/games/${builtin.internal}/day`, { sessionToken: live.token });
        const published = parseGridDay(payload);
        if (!published) {
          throw new Error(
            "This games service does not publish the boards for a day yet, so there is nothing to play here.",
          );
        }
        // The day carries the wins the service already holds, so a day finished elsewhere — another tab, or
        // before this page was opened — reads as finished here rather than being offered again.
        const recorded = recordedVerdicts(published);
        setDay(published);
        setTurns(published.levels.map(freshTurns));
        setVerdicts(recorded);
        setSelected(dayProgress(published, recorded).nextLevel ?? 0);
        setReviewing(false);
        setSubmitError(null);
      } catch (problem) {
        setError(reasonOf(problem, "The day could not be read, so nothing was started."));
      } finally {
        setBusy(false);
      }
    })();
  }, [builtin, ensureSession]);

  const level = day?.levels[selected] ?? null;
  const levelTurns = turns[selected] ?? [];
  const solved = verdicts[selected]?.win === true;
  const moves = level ? movesFor(level, levelTurns) : 0;
  // One number per thing: a recorded level shows what its win cost, not the turns the board is resting at.
  const shownMoves = level && verdicts[level.level]?.recorded ? verdicts[level.level].moves ?? "?" : moves;
  // A verdict this session received, as opposed to one the day carried when it loaded. The day panel appears the
  // moment the tenth level is won, and it must not take the confirmation of that tenth answer with it.
  const liveVerdict = verdicts[selected] !== undefined && !verdicts[selected].recorded;
  // Counted from the service's verdicts, never from the boards: a level the page has not asked about is unsolved.
  const progress = day ? dayProgress(day, verdicts) : null;

  const turn = (index: number) => {
    if (!level || solved) return;
    setTurns((previous) => previous.map((row, at) => (at === selected ? rotate(level, row, index) : row)));
    setSubmitError(null);
  };

  const reset = () => {
    if (!level) return;
    setTurns((previous) => previous.map((row, at) => (at === selected ? freshTurns(level) : row)));
    setSubmitError(null);
  };

  const submit = () => {
    if (!day || !level || !walletAddress) return;
    const date = day.date;
    const answerTurns = levelTurns;
    setSubmitting(true);
    setSubmitError(null);
    void (async () => {
      try {
        const live = await ensureSession();
        const request = buildAnswerRequest(date, level, walletAddress, answerTurns);
        const payload = await gamesPost("/api/games/grid/answers", request, { sessionToken: live.token });
        const verdict = verdictFromResponse(payload);
        if (!verdict) {
          throw new Error("The games service answered with a verdict this page cannot read. Nothing was recorded here.");
        }
        setVerdicts((previous) => ({ ...previous, [level.level]: verdict }));
      } catch (problem) {
        setSubmitError(reasonOf(problem, "The answer was not judged, so nothing was recorded."));
      } finally {
        setSubmitting(false);
      }
    })();
  };

  if (!builtin || runtimePath(gameId) === null) {
    return (
      <div className="mx-auto w-full max-w-3xl px-4 pb-24 pt-24 sm:px-6 sm:pt-28">
        <Link
          href="/games"
          className="inline-flex items-center gap-2 font-mono text-[11px] uppercase tracking-[0.16em] text-platinum-muted hover:text-cyan-glow"
        >
          <ArrowLeft className="h-3.5 w-3.5" aria-hidden="true" /> All games
        </Link>
        <div role="status" className="mt-8 border border-dashed border-platinum/20 px-6 py-14 text-center">
          <h1 className="font-space-grotesk text-2xl font-bold uppercase tracking-[0.1em] text-platinum">
            Not played here
          </h1>
          <p className="mx-auto mt-3 max-w-md text-sm leading-6 text-platinum/70">
            This site has no runtime for that game. A published game runs either here or on its owner&apos;s own
            server, and only the second kind leaves this site.
          </p>
        </div>
      </div>
    );
  }

  return (
    <div className="mx-auto w-full max-w-4xl px-4 pb-24 pt-24 sm:px-6 sm:pt-28">
      <Link
        href={`/games/${gameId}`}
        className="inline-flex items-center gap-2 font-mono text-[11px] uppercase tracking-[0.16em] text-platinum-muted hover:text-cyan-glow"
      >
        <ArrowLeft className="h-3.5 w-3.5" aria-hidden="true" /> Back to the game
      </Link>

      <p className="mt-6 font-mono text-[10px] uppercase tracking-[0.2em] text-cyan-glow">Built-in runtime</p>
      <h1 className="mt-2 font-space-grotesk text-4xl font-bold uppercase leading-none tracking-tight text-platinum sm:text-5xl">
        {builtin.label}
      </h1>
      <p className="mt-4 max-w-2xl text-sm leading-6 text-platinum/75">
        Turn the tiles until the start reaches the target. The board and its par come from the games service, and it
        judges every answer — this page draws what it is given and sends what the player does.
      </p>

      {/* The ids are for support and for comparing a page against the service, not for a player deciding to play.
          They stay on the page and out of the way: a disclosure costs one click and reads as detail, not headline. */}
      <details className="mt-6 border border-platinum/10 bg-ink-black px-5 py-3">
        <summary className="cursor-pointer font-mono text-[10px] uppercase tracking-[0.16em] text-platinum-muted hover:text-cyan-glow">
          Identifiers
        </summary>
        <dl className="mt-3 grid gap-2 font-mono text-[11px] sm:grid-cols-3">
          <div>
            <dt className="text-platinum-muted">Catalog game</dt>
            <dd className="mt-1 break-all text-platinum/85">{builtin.catalogGameId}</dd>
          </div>
          <div>
            <dt className="text-platinum-muted">Runtime game</dt>
            <dd className="mt-1 break-all text-platinum/85">{builtin.registryGameId}</dd>
          </div>
          <div>
            <dt className="text-platinum-muted">AppChain</dt>
            <dd className="mt-1 text-platinum/85">#{builtin.chainId}</dd>
          </div>
        </dl>
      </details>

      <div className="mt-4 flex flex-wrap items-center gap-x-6 gap-y-2 border border-platinum/10 px-5 py-3 font-mono text-[11px]">
        {prize === undefined ? (
          <span className="text-platinum-muted">Reading payout status…</span>
        ) : prize.kind === "unknown" ? (
          // Unreadable is not a refusal: nothing is claimed about prizes either way, and the player is told which.
          <span className="flex items-center gap-2 text-platinum-muted">
            <ShieldAlert className="h-3.5 w-3.5 text-amber-300/70" aria-hidden="true" />
            Payout status could not be read
          </span>
        ) : prize.kind === "off" ? (
          <span className="flex items-center gap-2 text-platinum-muted">
            <ShieldAlert className="h-3.5 w-3.5 text-amber-300/70" aria-hidden="true" />
            Prizes not enabled yet
          </span>
        ) : prize.kind === "held" ? (
          <>
            <span className="flex items-center gap-2 text-platinum/80">
              <ShieldAlert className="h-3.5 w-3.5 text-amber-300" aria-hidden="true" />
              Prizes held
            </span>
            <span className="text-platinum-muted">
              {prize.because === "module_mismatch"
                ? "the approved verifier is not the engine this build runs"
                : "no approved verifier for this game's results yet"}
            </span>
          </>
        ) : (
          <>
            <span className="flex items-center gap-2 text-platinum/80">
              <ShieldCheck className="h-3.5 w-3.5 text-cyan-glow" aria-hidden="true" />
              Prizes enabled
            </span>
            {/* A game judged by this build has no module to name; one judged by an approved adapter names it. */}
            <span className="break-all text-platinum-muted">
              {prize.module ? `module ${prize.module.slice(0, 16)}…` : "judged by the engine in this build"}
            </span>
          </>
        )}
        {/* Nothing on this page can record a result or move units, so nothing here costs any: the fee badge states
            that, and this comment used to claim an engine opponent the Grid page has never had. */}
        <span className="text-platinum-muted">No entry fee</span>
      </div>

      {/* Rewards go to addresses that exist on the chain — a balance or a nonce, asked of the node before the pool is
          touched. A wallet with neither finishes ten boards and is paid nothing, and the day's own row says only that
          afterwards. Said before the first move, and only when the prize switch is on and the answer is a fact. */}
      {prize?.kind === "on" && walletAddress && onChain === false ? (
        <p
          role="status"
          className="mt-3 border border-amber-300/40 bg-amber-300/[0.06] px-4 py-3 text-sm leading-6 text-platinum/80"
        >
          This wallet has no balance or history on the chain yet. Rewards go to addresses that exist on the chain, so a
          finished day will be recorded and not paid until this wallet receives funds or sends a transaction.
        </p>
      ) : null}

      <section aria-labelledby="play-board" className="mt-6 border border-platinum/10 bg-ink-black p-5">
        <h2 id="play-board" className="font-mono text-[10px] uppercase tracking-[0.18em] text-platinum-muted">
          Today&apos;s boards
        </h2>

        {!walletAddress ? (
          <div className="mt-3">
            <p className="text-sm leading-6 text-platinum/70">
              This browser holds no wallet. A board belongs to an address, so there is nothing to load yet.{" "}
              <Link href="/login" className="text-cyan-glow/80 underline decoration-dotted underline-offset-4 hover:text-cyan-glow">
                Set up or unlock a wallet
              </Link>
              .
            </p>
            {/* Shown before a wallet exists, because "what is this game" is a fair question to ask first. It is
                decorative on purpose: the tiles are hidden from assistive technology so nobody is read three tiles
                they cannot play, and the caption says where the real board comes from. */}
            <figure className="mt-4 max-w-xl">
              <div aria-hidden="true">
                <GridBoard level={EXAMPLE_LEVEL} turns={freshTurns(EXAMPLE_LEVEL)} onTurn={() => {}} disabled />
              </div>
              <figcaption className="mt-2 font-mono text-[10px] uppercase tracking-[0.12em] text-platinum-muted">
                Example board · today&apos;s boards arrive from the service for your address
              </figcaption>
            </figure>
          </div>
        ) : null}

        {walletAddress && !unlocked ? (
          <p className="mt-3 flex items-center gap-2 text-sm leading-6 text-amber-300/90">
            <Lock className="h-4 w-4 shrink-0" aria-hidden="true" />
            The wallet is locked. Unlock it on this device; the session is signed with its key, so a locked wallet
            cannot be proved.
          </p>
        ) : null}

        {walletAddress ? (
          <button
            type="button"
            onClick={load}
            disabled={busy || !unlocked}
            aria-busy={busy}
            className="mt-4 inline-flex items-center gap-2 border border-cyan-glow bg-cyan-glow px-5 py-2.5 font-mono text-[11px] uppercase tracking-[0.16em] text-ink-black transition-opacity hover:opacity-90 disabled:cursor-not-allowed disabled:opacity-50"
          >
            {busy ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
            ) : (
              <Lock className="h-3.5 w-3.5" aria-hidden="true" />
            )}
            {day ? "Reload today's boards" : session ? "Load today's boards" : "Sign in and load today's boards"}
          </button>
        ) : null}

        {error ? (
          <p role="alert" className="mt-4 border border-amber-300/40 px-3 py-2 text-sm leading-6 text-amber-300/90">
            {error}
          </p>
        ) : null}
      </section>

      {day && level && (!progress?.complete || reviewing || liveVerdict) ? (
        <section aria-labelledby="play-level" className="mt-6 border border-platinum/10 bg-ink-black p-5">
          <div className="flex flex-wrap items-baseline justify-between gap-3">
            <h2 id="play-level" className="font-mono text-[10px] uppercase tracking-[0.18em] text-platinum-muted">
              {day.date} · level {level.level + 1} of {day.levels.length}
            </h2>
            <p className="font-mono text-[11px] text-platinum/75">
              moves {shownMoves} · par {level.par} · {level.width}×{level.height}
            </p>
          </div>

          {verdicts[level.level]?.recorded ? (
            <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.12em] text-cyan-glow/80">
              Recorded today · shown as published · not played again
            </p>
          ) : null}

          <div>
            <div className="mt-3 flex flex-wrap gap-1" role="tablist" aria-label="Levels">
              {day.levels.map((entry) => {
                const done = verdicts[entry.level]?.win === true;
                const current = entry.level === selected;
                return (
                  <button
                    key={entry.level}
                    type="button"
                    role="tab"
                    aria-selected={current}
                    onClick={() => {
                      setSelected(entry.level);
                      setSubmitError(null);
                    }}
                    className={[
                      "inline-flex min-h-9 items-center gap-1.5 border px-3 font-mono text-[10px] uppercase tracking-[0.12em] transition-colors",
                      current
                        ? "border-cyan-glow bg-cyan-glow/10 text-cyan-glow"
                        : "border-platinum/15 text-platinum/65 hover:border-cyan-glow/50 hover:text-cyan-glow",
                    ].join(" ")}
                  >
                    {entry.level + 1}
                    {done ? <Check className="h-3 w-3" aria-hidden="true" /> : null}
                  </button>
                );
              })}
            </div>

            <div className="mt-4 max-w-xl">
              <GridBoard level={level} turns={levelTurns} onTurn={turn} disabled={submitting || solved} />
            </div>

            <div className="mt-4 flex flex-wrap items-center gap-3">
              <button
                type="button"
                onClick={submit}
                disabled={submitting || solved || moves === 0}
                aria-busy={submitting}
                className="inline-flex items-center gap-2 border border-cyan-glow bg-cyan-glow px-5 py-2.5 font-mono text-[11px] uppercase tracking-[0.16em] text-ink-black transition-opacity hover:opacity-90 disabled:cursor-not-allowed disabled:opacity-50"
              >
                {submitting ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
                ) : (
                  <Send className="h-3.5 w-3.5" aria-hidden="true" />
                )}
                Submit the answer
              </button>
              <button
                type="button"
                onClick={reset}
                disabled={submitting || solved || moves === 0}
                className="inline-flex items-center gap-2 border border-platinum/15 px-4 py-2.5 font-mono text-[10px] uppercase tracking-[0.14em] text-platinum/70 transition-colors hover:border-cyan-glow/60 hover:text-cyan-glow disabled:cursor-not-allowed disabled:opacity-50"
              >
                <RotateCcw className="h-3.5 w-3.5" aria-hidden="true" /> Back to the start
              </button>
              <p className="font-mono text-[10px] uppercase tracking-[0.12em] text-platinum-muted">
                The service holds the verdict
              </p>
            </div>

            {submitError ? (
              <p role="alert" className="mt-4 border border-amber-300/40 px-3 py-2 text-sm leading-6 text-amber-300/90">
                {submitError}
              </p>
            ) : null}

            {verdicts[level.level] ? (
              <VerdictPanel
                verdict={verdicts[level.level]}
                onNext={
                  // A win on the last level used to leave a "Next level" button that went nowhere: there is no
                  // level after ten, and the day's boards are fixed until 00:00 UTC. The day panel says so.
                  progress && progress.nextLevel !== null && progress.nextLevel !== level.level
                    ? () => setSelected(progress.nextLevel as number)
                    : null
                }
              />
            ) : null}
          </div>
        </section>
      ) : null}

      {day && progress && progress.complete ? (
        <DayCompletePanel
          day={day}
          progress={progress}
          onReview={() => {
            setSelected(0);
            setReviewing(true);
          }}
          gameId={gameId}
        />
      ) : null}

      <p className="mt-6 font-mono text-[10px] uppercase tracking-[0.14em] text-platinum-muted">
        Every answer is replayed by the games service. Nothing on this page can record a result.
      </p>
    </div>
  );
}

function VerdictPanel({ verdict, onNext }: { verdict: GridVerdict; onNext: (() => void) | null }) {
  if (verdict.win) {
    return (
      <div role="status" className="mt-4 border border-cyan-glow/40 bg-cyan-glow/[0.06] px-4 py-3">
        <p className="flex items-center gap-2 font-mono text-[11px] uppercase tracking-[0.14em] text-cyan-glow">
          <Check className="h-3.5 w-3.5" aria-hidden="true" />
          {verdict.recorded ? "Recorded today" : verdict.verified ? "Verified win" : "Win recorded"}
          {verdict.duplicate ? " · already recorded" : ""}
        </p>
        <p className="mt-2 text-sm leading-6 text-platinum/80">
          The service connected the route in {verdict.moves ?? "?"} moves, against a par of {verdict.par ?? "?"}
          {verdict.limit === null ? "" : ` and a limit of ${verdict.limit}`}.{" "}
          {/* The service sends the reason and its own sentence for every answer (`reason`, `message`). A fixed line
              here said "this deployment keeps the game free", which was wrong for two different causes at once: a
              level never pays on its own, and a refused day has a reason of its own. */}
          {verdict.outcome === "rewarded"
            ? "Its reward was reserved from this game's own pool."
            : verdict.message ?? "This answer is recorded and paid nothing."}
        </p>
        {onNext ? (
          <button
            type="button"
            onClick={onNext}
            className="mt-3 inline-flex items-center gap-2 border border-platinum/15 px-3 py-2 font-mono text-[10px] uppercase tracking-[0.14em] text-platinum/75 transition-colors hover:border-cyan-glow/60 hover:text-cyan-glow"
          >
            Next level
          </button>
        ) : null}
      </div>
    );
  }

  return (
    <div role="status" className="mt-4 border border-amber-300/40 px-4 py-3">
      <p className="font-mono text-[11px] uppercase tracking-[0.14em] text-amber-300/90">Not a win</p>
      <p className="mt-2 text-sm leading-6 text-platinum/80">
        {verdict.message ??
          verdict.reason ??
          "The service replayed the answer and the route did not connect. Nothing was recorded; the board is unchanged and can be tried again."}
      </p>
      {verdict.reason && verdict.message ? (
        <p className="mt-1 font-mono text-[10px] uppercase tracking-[0.12em] text-platinum-muted">{verdict.reason}</p>
      ) : null}
    </div>
  );
}
