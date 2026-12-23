"use client";

import { Loader2, LockKeyhole, RotateCcw } from "lucide-react";
import Link from "next/link";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import ChessBoard from "@/components/games/play/ChessBoard";
import { useWalletSession } from "@/components/wallet/WalletSessionProvider";
import { providerSigner } from "@/lib/games-admin-signing";
import { playErrorMessage } from "@/lib/games-play";
import {
  logoutGamesSession,
  requestGamesChallenge,
  sessionEndingReason,
  verifyGamesChallenge,
  type GamesSession,
} from "@/lib/games-session";
import { isGamesApiError } from "@/lib/games-transport";
import { CHESS_CHAIN_ID, resultPayloadHex } from "@/lib/chess-result";
import {
  MIN_CHESS_PLIES,
  newChessGameId,
  reportChessResult,
  type ChessResultReport,
} from "@/lib/chess-report";
import { requestChessStart, type ChessStart } from "@/lib/chess-start";
import {
  colourOf,
  gameOutcome,
  isInCheck,
  legalMoves,
  newGame,
  playMove,
  PROMOTION_CODES,
  squareName,
  WHITE,
  type ChessGame,
  type GameOutcome,
  type Move,
  type Position,
  type Promotion,
} from "@/lib/chess-rules";
import {
  decryptWalletSeed,
  deriveIdentityFromStoredSeed,
  storedPublicKeyToBytes,
  type LocalWalletKeyMaterial,
  type StoredWallet,
} from "@/lib/wallet-crypto";

/**
 * Ultra Chess, played in the browser.
 *
 * The board is public: a position can be read without a wallet, which is what makes this page something a
 * screen reader, a crawler or a curious visitor can reach. A wallet is the identity a **result** is filed on, so it
 * is asked for when a result is reported (or when a Random start is drawn), and not before.
 *
 * The rules are `chess-rules.ts`; the payload is `chess-result.ts`; the service call is `chess-report.ts`. This
 * component owns only what a screen owns: which square is picked, which mode the next game is, whether a session
 * exists, and what the service said. It never decides legality and never decides a result.
 *
 * Two limits are stated rather than hidden:
 *
 * * Both sides are played on this board. There is no opponent process, so the finished game is a local record; the
 *   service replays it, and says the result is not `verified`, because no approved verifier judges chess.
 * * A Random game starts from the FEN the service issued to this wallet today. The client asks for it and validates
 *   it; it never shuffles a start of its own, because a position the service never issued is not a position the
 *   referee can bind the game to.
 */

const PROMOTION_NAMES: Readonly<Record<number, string>> = { 2: "Rook", 3: "Bishop", 4: "Knight", 1: "Queen" };

export interface ChessPlayProps {
  /** The game's own id, which is what the report names — not the registry identity of Ultra Chess. */
  readonly gameId: string;
}

type Mode = "classic" | "random";

export default function ChessPlay({ gameId }: ChessPlayProps) {
  const { sessionState, walletAddress, storedWallet, localProvider, unlock } = useWalletSession();

  const [session, setSession] = useState<GamesSession | null>(null);
  const [signing, setSigning] = useState(false);
  const [signError, setSignError] = useState<string | null>(null);

  const [mode, setMode] = useState<Mode>("classic");
  const [gameMode, setGameMode] = useState<Mode>("classic");
  const [game, setGame] = useState<ChessGame>(() => newGame());
  const [selected, setSelected] = useState<number | null>(null);
  const [promotion, setPromotion] = useState<{ from: number; to: number } | null>(null);

  const [start, setStart] = useState<ChessStart | null>(null);
  const [starting, setStarting] = useState(false);
  const [startError, setStartError] = useState<string | null>(null);

  const [report, setReport] = useState<ChessResultReport | null>(null);
  const [reportError, setReportError] = useState<string | null>(null);
  const [reporting, setReporting] = useState(false);
  const [sentPayload, setSentPayload] = useState<string | null>(null);
  const reportStarted = useRef(false);
  // One id per game: the listing id this page is opened with is the same for every game, and the service treats
  // `game_id` as unique — a second game under it is a duplicate, another wallet's is a conflict.
  const gameReportId = useRef<string>(newChessGameId());

  const outcome: GameOutcome = useMemo(() => gameOutcome(game), [game]);
  const moves: readonly Move[] = useMemo(() => legalMoves(game.position), [game]);
  const finished = outcome.kind !== "ongoing";

  const begin = useCallback((next: Mode, position?: Position) => {
    if (next === "random" && position === undefined) return;
    setGameMode(next);
    setGame(newGame(position));
    setSelected(null);
    setPromotion(null);
    setReport(null);
    setReportError(null);
    setReporting(false);
    setSentPayload(null);
    reportStarted.current = false;
    gameReportId.current = newChessGameId();
  }, []);

  // A lock ends the session wherever it happens, on the same rule the portal uses: a token whose key is gone is
  // still spendable, so holding one would be a claim this page cannot make.
  useEffect(() => {
    const reason = sessionEndingReason(session, { unlocked: sessionState === "unlocked", address: walletAddress });
    if (!session || !reason) return;
    const { token } = session;
    setSession(null);
    void logoutGamesSession(token).catch(() => undefined);
  }, [session, sessionState, walletAddress]);

  const signIn = useCallback(async () => {
    if (!localProvider || !walletAddress) return;
    setSigning(true);
    setSignError(null);
    try {
      const challenge = await requestGamesChallenge(walletAddress);
      setSession(await verifyGamesChallenge(challenge, providerSigner(localProvider)));
    } catch (caught) {
      setSession(null);
      setSignError(playErrorMessage(caught));
    } finally {
      setSigning(false);
    }
  }, [localProvider, walletAddress]);

  const loadStart = useCallback(async (): Promise<ChessStart | null> => {
    if (session === null || walletAddress === null) {
      setStartError("Sign in with your wallet to draw this wallet's Random start.");
      return null;
    }
    setStarting(true);
    setStartError(null);
    try {
      const issued = await requestChessStart({ session, address: session.address });
      setStart(issued);
      return issued;
    } catch (caught) {
      setStartError(describeFailure(caught));
      return null;
    } finally {
      setStarting(false);
    }
  }, [session, walletAddress]);

  /**
   * Choose the mode for the next game.
   *
   * A board with nothing played on it is not a game in progress, so the choice starts that game at once. A Random
   * choice has to ask the service first: there is no position until one is issued, and the board must not show a
   * position the report could not name.
   */
  const chooseMode = useCallback(
    (next: Mode) => {
      setMode(next);
      const untouched = game.moves.length === 0;
      const mayRestart = untouched || finished;
      if (next === "classic") {
        if (mayRestart) begin("classic");
        return;
      }
      if (start !== null) {
        if (mayRestart) begin("random", start.position);
        return;
      }
      void loadStart().then((issued) => {
        if (issued !== null && mayRestart) begin("random", issued.position);
      });
    },
    [begin, finished, game.moves.length, loadStart, start],
  );

  const startGame = useCallback(
    async (next: Mode) => {
      if (next === "classic") {
        begin("classic");
        return;
      }
      const issued = start ?? (await loadStart());
      if (issued !== null) begin("random", issued.position);
    },
    [begin, loadStart, start],
  );

  const sessionAddress = session?.address ?? null;

  /**
   * Report the finished game once.
   *
   * A guard rather than a dependency: the effect may re-run while a submission is in flight, and sending the same
   * game twice would ask the service for a second receipt of one win.
   */
  useEffect(() => {
    if (outcome.kind !== "mate" || outcome.winner !== WHITE) return;
    if (session === null || sessionAddress === null) return;
    if (sessionAddress.toLowerCase() !== (walletAddress ?? "").toLowerCase()) return;
    if (game.moves.length < MIN_CHESS_PLIES) return;
    if (reportStarted.current || reporting || report !== null) return;

    reportStarted.current = true;
    setReporting(true);
    setReportError(null);
    try {
      const payloadHex = resultPayloadHex({
        game,
        chainId: CHESS_CHAIN_ID,
        day: daysSinceEpoch(),
        playerSide: WHITE,
        claimed: "win",
      });
      setSentPayload(payloadHex);
      void reportChessResult({
        session,
        address: sessionAddress,
        gameId: gameReportId.current,
        mode: gameMode,
        plies: game.moves.length,
        payloadHex,
      })
        .then((answered) => setReport(answered))
        .catch((error: unknown) => {
          reportStarted.current = false;
          setReportError(describeFailure(error));
        })
        .finally(() => setReporting(false));
    } catch (error) {
      reportStarted.current = false;
      setReporting(false);
      setReportError(describeFailure(error));
    }
  }, [game, outcome, session, sessionAddress, walletAddress, reporting, report, gameId, gameMode]);

  const onSquare = useCallback(
    (square: number) => {
      if (outcome.kind !== "ongoing" || promotion !== null) return;
      if (selected !== null) {
        const candidates = moves.filter((candidate) => candidate.from === selected && candidate.to === square);
        if (candidates.length > 1) {
          setPromotion({ from: selected, to: square });
          return;
        }
        if (candidates.length === 1) {
          const next = playMove(game, candidates[0]);
          if (next !== null) {
            setGame(next);
            setSelected(null);
          }
          return;
        }
      }
      const piece = game.position.squares[square];
      setSelected(piece !== 0 && colourOf(piece) === game.position.sideToMove ? square : null);
    },
    [game, outcome, promotion, selected, moves],
  );

  const commitPromotion = useCallback(
    (code: Promotion) => {
      if (promotion === null) return;
      const next = playMove(game, { from: promotion.from, to: promotion.to, promotion: code });
      if (next !== null) {
        setGame(next);
        setSelected(null);
        setPromotion(null);
      }
    },
    [game, promotion],
  );

  const status = describeStatus(outcome, game, mode, start !== null);
  const lastMove = game.moves.length > 0 ? game.moves[game.moves.length - 1] : null;

  return (
    <div className="mx-auto w-full max-w-6xl px-4 pb-24 pt-24 sm:px-6 sm:pt-28">
      <div className="mb-8 border-b border-platinum/15 pb-6">
        <h1 className="font-space-grotesk text-3xl font-bold uppercase tracking-tight text-platinum sm:text-4xl">
          Ultra Chess
        </h1>
        <p className="mt-3 max-w-2xl text-sm leading-7 text-platinum/60">
          Classic and Random. Both sides are played on this board; the games service replays every move and files
          the result.
        </p>
      </div>

      <div className="grid gap-8 lg:grid-cols-[34rem_minmax(0,1fr)] lg:items-start lg:gap-12">
        <div className="w-full min-w-0 max-w-[34rem]">
          <ChessBoard
            position={game.position}
            selected={selected}
            moves={moves}
            lastMove={lastMove}
            inCheck={!finished && isInCheck(game.position)}
            disabled={finished}
            onSquare={onSquare}
          />

          {promotion !== null ? (
            <div className="mt-4 border border-cyan-glow/30 bg-cyan-glow/[0.04] p-4">
              <p className="font-mono text-[10px] uppercase tracking-[0.16em] text-cyan-glow">
                Promote {squareName(promotion.from)}–{squareName(promotion.to)} to
              </p>
              <div className="mt-3 flex flex-wrap gap-2">
                {PROMOTION_CODES.map((code) => (
                  <button
                    key={code}
                    type="button"
                    onClick={() => commitPromotion(code)}
                    className="min-h-11 border border-platinum/20 px-4 font-mono text-[10px] uppercase tracking-[0.14em] text-platinum transition-colors hover:border-cyan-glow hover:text-cyan-glow focus:outline-none focus:ring-2 focus:ring-cyan-glow"
                  >
                    {PROMOTION_NAMES[code]}
                  </button>
                ))}
              </div>
            </div>
          ) : null}

          <p
            role="status"
            aria-live="polite"
            className="mt-5 font-mono text-xs leading-6 tracking-[0.06em] text-platinum/80"
          >
            {status}
          </p>
        </div>

        <div className="w-full divide-y divide-platinum/10 border-y border-platinum/15">
          <Strip label="Session">
            {sessionState === "checking" ? (
              <p role="status" className="font-mono text-[11px] text-platinum-muted">
                Reading the local wallet…
              </p>
            ) : session !== null ? (
              <div className="space-y-2">
                <p className="font-mono text-[11px] text-platinum">{shortAddress(session.address)}</p>
                <p className="text-xs leading-5 text-platinum-muted">
                  Signed in. The reported result is filed on this address.
                </p>
              </div>
            ) : sessionState === "none" ? (
              <div className="space-y-2">
                <p className="text-xs leading-5 text-platinum-muted">
                  This browser holds no wallet. You can play; a result needs a wallet to be filed on.
                </p>
                <Link
                  href="/send-ultra"
                  className="inline-flex min-h-11 items-center font-mono text-[10px] uppercase tracking-[0.14em] text-cyan-glow underline decoration-cyan-glow/40 underline-offset-4 focus:outline-none focus:ring-2 focus:ring-cyan-glow"
                >
                  Create or restore a wallet
                </Link>
              </div>
            ) : sessionState === "locked" && storedWallet ? (
              <UnlockInline wallet={storedWallet} onUnlocked={(material) => unlock(material)} />
            ) : (
              <div className="space-y-3">
                <p className="text-xs leading-5 text-platinum-muted">
                  No session. Signing the service&apos;s challenge proves this wallet; the result travels on it.
                </p>
                <button
                  type="button"
                  onClick={() => void signIn()}
                  disabled={signing || !localProvider}
                  aria-busy={signing}
                  className="inline-flex min-h-11 w-full items-center justify-center gap-2 bg-cyan-glow px-4 font-mono text-[10px] font-black uppercase tracking-[0.14em] text-ink-black transition-colors hover:bg-platinum focus:outline-none focus:ring-2 focus:ring-cyan-glow focus:ring-offset-2 focus:ring-offset-ink-black disabled:cursor-wait disabled:opacity-60"
                >
                  {signing ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
                  ) : (
                    <LockKeyhole className="h-3.5 w-3.5" aria-hidden="true" />
                  )}
                  {signing ? "Signing in" : "Sign in with wallet"}
                </button>
                {signError !== null ? (
                  <p role="alert" className="border border-amber-300/40 px-3 py-2 text-xs leading-5 text-amber-200/90">
                    {signError}
                  </p>
                ) : null}
              </div>
            )}
          </Strip>

          <Strip label="Mode">
            <div role="radiogroup" aria-label="Mode for the next game" className="grid grid-cols-2 gap-px bg-platinum/10">
              {(["classic", "random"] as const).map((candidate) => {
                const active = mode === candidate;
                return (
                  <button
                    key={candidate}
                    type="button"
                    role="radio"
                    aria-checked={active}
                    onClick={() => chooseMode(candidate)}
                    className={[
                      "min-h-11 bg-ink-black px-3 font-mono text-[10px] uppercase tracking-[0.14em] transition-colors",
                      "border-b-2",
                      "focus:outline-none focus:ring-2 focus:ring-cyan-glow focus:ring-offset-2 focus:ring-offset-ink-black",
                      active ? "border-cyan-glow text-cyan-glow" : "border-transparent text-platinum-muted hover:text-platinum",
                    ].join(" ")}
                  >
                    {candidate === "classic" ? "Classic" : "Random"}
                  </button>
                );
              })}
            </div>

            {!finished && mode !== gameMode ? (
              <p className="mt-2 text-xs leading-5 text-platinum-muted">This mode applies to the next game.</p>
            ) : null}

            {starting ? (
              <p role="status" className="mt-2 flex items-center gap-2 font-mono text-[11px] text-platinum">
                <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" /> Drawing this wallet&apos;s start…
              </p>
            ) : null}

            {startError !== null ? (
              <p role="alert" className="mt-2 border border-amber-300/40 px-3 py-2 text-xs leading-5 text-amber-200/90">
                {startError}
              </p>
            ) : null}

            {start === null ? (
              <p className="mt-2 text-xs leading-5 text-platinum-muted">
                Random is drawn by the service: one position per wallet per UTC day.
              </p>
            ) : (
              <div className="mt-2 space-y-1">
                <p className="font-mono text-[10px] uppercase tracking-[0.14em] text-platinum-muted">
                  {start.day}
                  {start.reused ? " — already issued today" : " — issued now"}
                </p>
                <p className="break-all font-mono text-[10px] leading-5 text-platinum-muted">{start.fen}</p>
              </div>
            )}
          </Strip>

          <Strip label="Position">
            <dl className="space-y-1.5 font-mono text-[11px]">
              <Row label="Moves" value={String(game.moves.length)} />
              <Row
                label="Last"
                value={lastMove === null ? "—" : `${squareName(lastMove.from)}–${squareName(lastMove.to)}`}
              />
              <Row label="Mode" value={gameMode === "classic" ? "Classic" : "Random"} />
            </dl>
            <button
              type="button"
              onClick={() => void startGame(mode)}
              disabled={starting}
              className="mt-3 inline-flex min-h-11 w-full items-center justify-center gap-2 border border-platinum/20 px-4 font-mono text-[10px] uppercase tracking-[0.14em] text-platinum transition-colors hover:border-cyan-glow hover:text-cyan-glow focus:outline-none focus:ring-2 focus:ring-cyan-glow focus:ring-offset-2 focus:ring-offset-ink-black disabled:cursor-wait disabled:opacity-45"
            >
              <RotateCcw className="h-3.5 w-3.5" aria-hidden="true" /> New game
            </button>
          </Strip>

          <Strip label="Report">
            <ReportPanel
              outcome={outcome}
              report={report}
              reportError={reportError}
              reporting={reporting}
              signedIn={session !== null}
              plies={game.moves.length}
              payloadHex={sentPayload}
            />
          </Strip>
        </div>
      </div>
    </div>
  );
}

function Strip({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <section className="py-4">
      <h2 className="font-mono text-[10px] uppercase tracking-[0.18em] text-platinum-muted">{label}</h2>
      <div className="mt-2">{children}</div>
    </section>
  );
}

function Row({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex items-baseline justify-between gap-3">
      <dt className="text-platinum-muted">{label}</dt>
      <dd className="text-platinum">{value}</dd>
    </div>
  );
}

/**
 * The way in, in the strip that needs it: this page signs with the key, so it asks for the password here rather than
 * sending a player to another page and losing the unlocked key on the way back. Recovery stays on the wallet page,
 * which owns the rules about a recovery phrase.
 */
function UnlockInline({
  wallet,
  onUnlocked,
}: {
  readonly wallet: StoredWallet;
  readonly onUnlocked: (material: LocalWalletKeyMaterial) => void;
}) {
  const [password, setPassword] = useState("");
  const [status, setStatus] = useState<"idle" | "unlocking" | "error">("idle");
  const [error, setError] = useState("");

  const submit = async (event: React.FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setError("");
    setStatus("unlocking");
    try {
      const seed = await decryptWalletSeed(wallet.encryptedSeed, password);
      try {
        const material = await deriveIdentityFromStoredSeed(
          seed,
          storedPublicKeyToBytes(wallet),
          wallet.address,
          wallet.createdAt,
        );
        setPassword("");
        setStatus("idle");
        onUnlocked(material);
      } finally {
        seed.fill(0);
      }
    } catch (caught) {
      setPassword("");
      setStatus("error");
      setError(caught instanceof Error ? caught.message : "That password did not unlock this wallet.");
    }
  };

  return (
    <form className="space-y-3" onSubmit={submit} noValidate aria-busy={status === "unlocking"}>
      <p className="text-xs leading-5 text-platinum-muted">
        Wallet {shortAddress(wallet.address)} is locked. Unlock it to sign in and report a result.
      </p>
      <div className="space-y-2">
        <label
          htmlFor="chess-wallet-password"
          className="font-mono text-[10px] uppercase tracking-[0.16em] text-platinum-muted"
        >
          Wallet password
        </label>
        <input
          id="chess-wallet-password"
          name="walletPassword"
          type="password"
          autoComplete="current-password"
          required
          value={password}
          onChange={(event) => {
            setPassword(event.target.value);
            setError("");
            setStatus("idle");
          }}
          aria-invalid={Boolean(error)}
          aria-describedby={error ? "chess-wallet-error" : undefined}
          className="h-11 w-full border border-platinum/15 bg-platinum/[0.03] px-3 font-mono text-sm text-platinum transition-colors focus:border-cyan-glow focus:outline-none focus:ring-1 focus:ring-cyan-glow/40 aria-[invalid=true]:border-red-300"
        />
        {error ? (
          <p id="chess-wallet-error" role="alert" className="font-mono text-xs leading-5 text-red-300">
            {error}
          </p>
        ) : null}
      </div>
      <button
        type="submit"
        disabled={status === "unlocking" || password.length === 0}
        className="inline-flex min-h-11 w-full items-center justify-center bg-cyan-glow px-4 font-mono text-[10px] font-black uppercase tracking-[0.14em] text-ink-black transition-colors hover:bg-platinum focus:outline-none focus:ring-2 focus:ring-cyan-glow focus:ring-offset-2 focus:ring-offset-ink-black disabled:cursor-wait disabled:opacity-50"
      >
        {status === "unlocking" ? "Unlocking wallet…" : "Unlock wallet"}
      </button>
      <p className="text-xs leading-5 text-platinum-muted">
        Forgotten the password?{" "}
        <Link href="/send-ultra" className="underline decoration-platinum/30 underline-offset-4 hover:text-cyan-glow">
          Restore or replace this wallet
        </Link>{" "}
        on the wallet page, then come back here.
      </p>
    </form>
  );
}

interface ReportPanelProps {
  readonly outcome: GameOutcome;
  readonly report: ChessResultReport | null;
  readonly reportError: string | null;
  readonly reporting: boolean;
  readonly signedIn: boolean;
  readonly plies: number;
  readonly payloadHex: string | null;
}

function ReportPanel({ outcome, report, reportError, reporting, signedIn, plies, payloadHex }: ReportPanelProps) {
  if (outcome.kind === "ongoing") {
    return <p className="text-xs leading-5 text-platinum-muted">Nothing to report. The game is still being played.</p>;
  }
  if (outcome.kind === "draw") {
    return <p className="text-xs leading-5 text-platinum-muted">A draw is not reported. Only wins are recorded.</p>;
  }
  if (outcome.winner !== WHITE) {
    return <p className="text-xs leading-5 text-platinum-muted">Black won, so there is no win of yours to record.</p>;
  }
  if (plies < MIN_CHESS_PLIES) {
    return (
      <p className="text-xs leading-5 text-amber-200/90">
        The service records games of {MIN_CHESS_PLIES} plies or more. This one ended in {plies}, so it cannot be
        recorded.
      </p>
    );
  }
  if (reporting) {
    return (
      <p role="status" className="flex items-center gap-2 font-mono text-[11px] text-platinum">
        <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" /> Reporting the game…
      </p>
    );
  }
  if (report !== null) {
    return (
      <div data-testid="chess-report" data-verified={String(report.verified)} data-outcome={report.outcome ?? ""}>
        <dl className="space-y-1.5 font-mono text-[11px]">
          <Row label="Verified" value={report.verified ? "yes" : "no"} />
          <Row label="Outcome" value={report.outcome ?? "—"} />
          <Row label="Reward" value={`${report.rewardUnits} units`} />
          <Row label="Digest" value={`${report.payloadSha3.slice(0, 16)}…`} />
          {report.duplicate ? <Row label="Duplicate" value="already recorded" /> : null}
        </dl>
        {report.message !== null || report.reason !== null ? (
          <p className="mt-2 text-xs leading-5 text-platinum-muted">{report.message ?? report.reason}</p>
        ) : null}
        <p className="mt-2 text-xs leading-5 text-platinum-muted">
          {report.verified
            ? "The service verified this result."
            : "The service filed this as a claim: no approved verifier judges chess yet, so it is not verified."}
        </p>
        {payloadHex !== null ? (
          <details className="mt-3">
            <summary className="cursor-pointer font-mono text-[10px] uppercase tracking-[0.14em] text-platinum-muted">
              result/v1 payload
            </summary>
            <code className="mt-2 block break-all font-mono text-[10px] leading-5 text-platinum/70">{payloadHex}</code>
          </details>
        ) : null}
      </div>
    );
  }
  if (!signedIn) {
    return (
      <p className="text-xs leading-5 text-platinum-muted">
        Sign in above to report this game. Nothing is sent while no session exists.
      </p>
    );
  }
  return (
    <div className="space-y-2">
      <p className="text-xs leading-5 text-platinum-muted">The game is ready to report.</p>
      {reportError !== null ? (
        <p role="alert" className="border border-amber-300/40 px-3 py-2 text-xs leading-5 text-amber-200/90">
          {reportError}
        </p>
      ) : null}
    </div>
  );
}

/**
 * What the board is doing, in one sentence: whose move, whether it is check, and how many plies have been played.
 *
 * A problem with a Random start is said in the MODE strip, where the start lives, and not repeated here: the status
 * line describes the position that is on the board.
 */
function describeStatus(outcome: GameOutcome, game: ChessGame, mode: Mode, hasStart: boolean): string {
  if (outcome.kind === "mate") {
    return `Checkmate. ${outcome.winner === WHITE ? "White" : "Black"} wins after ${game.moves.length} plies.`;
  }
  if (outcome.kind === "draw") {
    return `Draw (${outcome.reason}) after ${game.moves.length} plies.`;
  }
  const side = game.position.sideToMove === WHITE ? "White" : "Black";
  const check = isInCheck(game.position) ? ", in check" : "";
  const random = mode === "random" && !hasStart ? " Random needs a start from the service." : "";
  return `${side} to move${check}. ${game.moves.length} plies played.${random}`;
}

function describeFailure(error: unknown): string {
  if (isGamesApiError(error)) return error.message;
  if (error instanceof Error && error.message.trim() !== "") return error.message;
  return "The request could not be completed.";
}

function shortAddress(address: string): string {
  return address.length <= 18 ? address : `${address.slice(0, 8)}…${address.slice(-6)}`;
}

function daysSinceEpoch(now = Date.now()): number {
  return Math.floor(now / 86_400_000);
}
