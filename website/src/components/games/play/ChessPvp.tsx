"use client";

import { Check, Copy, Loader2, LockKeyhole, RotateCcw } from "lucide-react";
import Link from "next/link";
import { usePathname } from "next/navigation";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import ChessBoard from "@/components/games/play/ChessBoard";
import { useWalletSession } from "@/components/wallet/WalletSessionProvider";
import { estimateTransactionFee, fetchAccount } from "@/lib/api";
import {
  boardForMode,
  boardFromTranscript,
  bothStakesHeld,
  colourOfPlayer,
  formatMatchCode,
  needsAcceptance,
  isFinished,
  isMatchCode,
  matchStateSentence,
  moveFromUci,
  newMatchId,
  normaliseMatchCode,
  otherColour,
  plyColour,
  reportOffer,
  sideOf,
  stakeOf,
  uciOf,
  winnerOf,
  type MatchColour,
} from "@/lib/chess-pvp";
import { CHESS_CHAIN_ID, resultPayloadHex } from "@/lib/chess-result";
import { MODE_RULES, promotionName, promotionOptions } from "@/lib/chess-ui";
import {
  isInCheck,
  playableMoves,
  squareName,
  type Move,
  type Promotion,
} from "@/lib/chess-rules";
import { gamesPost } from "@/lib/games-transport";
import { freshNonce } from "@/lib/games-admin";
import { playErrorMessage } from "@/lib/games-play";
import {
  matchStakePath,
  resolveStakeDraft,
  signMatchStakeWithProvider,
  MATCH_STAKE_UNITS,
} from "@/lib/match-stake";
import {
  eventDigest,
  matchDigest,
  moveDigest,
  providerEventSigner,
  startDigest,
  stateCommitment,
} from "@/lib/match-signing";
import {
  declareMatch,
  readMatch,
  readMatchMoves,
  refusalCode,
  startMatch,
  submitMatchMove,
  submitSignedEvent,
  wireProof,
  type MatchIdentity,
  type MatchMode,
  type MatchMovesReport,
  type MatchReport,
} from "@/lib/matches";
import { bytesToHex } from "@/lib/wallet-crypto";

/**
 * A chess match between two wallets.
 *
 * Unlike the board above it, nothing here is decided locally: the service owns the transcript, the turn, the outcome
 * and the match's own state. This screen shows what the service says and signs what a player decides — a
 * declaration, a stake, a start, a ply, a result. It draws no position from a transcript the service did not verify,
 * because an unverified list of moves is something somebody claimed, not a game.
 *
 * One deliberate difference from the phone: the phone's "Host" tab is the *receiver* of a code and its "Join" tab is
 * the one that creates the match, which reads backwards to anyone who has not used it. Here creating a match is
 * labelled "Create a match" (you are White, and you are given the code) and accepting one is "Join a match" (you
 * paste the code and are Black). The protocol underneath is the same one, and a match made on either client can be
 * joined on the other.
 */

/** Chess's registry identity: a match is filed under the runtime, not under the catalog listing this page is opened with. */
export const CHESS_MATCH_GAME_ID = "530bc94d06453de7d659cf0c5ca53487";

/** How often a match that is not being played is re-read: a lobby does not need the board's cadence. */
const LOBBY_POLL_MS = 3_000;
/** A board reads often while the other side is to move, and rarely while it is this side's move. */
const OPPONENT_TURN_POLL_MS = 2_000;
const OWN_TURN_POLL_MS = 10_000;

const ADDRESS_PATTERN = /^[0-9a-f]{64}$/;

export interface ChessPvpProps {
  /**
   * The listing the page was opened under: the address of the lobby's own page and nothing else. A match is filed
   * under the runtime id (`CHESS_MATCH_GAME_ID`), so a listing id that disagreed with it could only ever build a
   * link, never a request.
   */
  readonly gameId: string;
  readonly onLeave: () => void;
}

export default function ChessPvp({ gameId, onLeave }: ChessPvpProps) {
  const { sessionState, walletAddress, localProvider } = useWalletSession();

  const [pane, setPane] = useState<"create" | "join">("create");
  /**
   * The ruleset a new match is created under.
   *
   * It is chosen once, here, and then read from the row: the declaration signs it, so it cannot be changed after the
   * first signature — and a joiner reads it from the service rather than from a control of their own.
   */
  const [modeChoice, setModeChoice] = useState<MatchMode>("classic");
  const [opponentInput, setOpponentInput] = useState("");
  const [codeInput, setCodeInput] = useState("");

  const [match, setMatch] = useState<MatchReport | null>(null);
  const [moves, setMoves] = useState<MatchMovesReport | null>(null);
  const [busy, setBusy] = useState<"create" | "join" | "stake" | "start" | "move" | "event" | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  const [selected, setSelected] = useState<number | null>(null);
  const [promotion, setPromotion] = useState<{ from: number; to: number } | null>(null);
  const [resignOpen, setResignOpen] = useState(false);
  const [filed, setFiled] = useState<string | null>(null);

  const now = useCallback(() => Math.floor(Date.now() / 1_000), []);
  const signer = useMemo(() => (localProvider ? providerEventSigner(localProvider) : null), [localProvider]);

  const identity: MatchIdentity | null = useMemo(
    () => (match === null ? null : { gameId: CHESS_MATCH_GAME_ID, chainId: CHESS_MATCH_CHAIN_ID, matchId: match.matchId }),
    [match],
  );
  const identityKey = identity === null ? null : `${identity.gameId}/${identity.matchId}`;

  const myColour: MatchColour | null = useMemo(
    () => (match === null || !walletAddress ? null : colourOfPlayer(match, walletAddress)),
    [match, walletAddress],
  );
  const opponentAddress = useMemo(() => {
    if (match === null || myColour === null) return null;
    return myColour === "white" ? match.black : match.white;
  }, [match, myColour]);

  /** The board the verified transcript describes, or null while there is nothing to draw. */
  const game = useMemo(() => {
    if (moves === null || !moves.verified) return null;
    return boardFromTranscript(boardForMode(match?.mode ?? modeChoice), moves.moves);
  }, [moves, match?.mode, modeChoice]);

  const position = game?.position ?? null;
  const finished = isFinished(moves);
  const myTurn =
    position !== null && myColour !== null && !finished && position.sideToMove === sideOf(myColour);

  // `playableMoves`, not `legalMoves`: in Anti-Chess a capture that exists must be taken, and a board that offered
  // the quiet moves too would be offering moves the referee refuses.
  const boardMoves: readonly Move[] = useMemo(
    () => (position === null || selected === null ? [] : playableMoves(position).filter((move) => move.from === selected)),
    [position, selected],
  );
  const lastMove = useMemo<Move | null>(() => {
    if (moves === null || moves.moves.length === 0) return null;
    return moveFromUci(moves.moves[moves.moves.length - 1]);
  }, [moves]);

  // --- reading ---------------------------------------------------------------------------------

  const refresh = useCallback(async () => {
    if (identity === null) return;
    try {
      const [nextMatch, nextMoves] = await Promise.all([readMatch(identity), readMatchMoves(identity)]);
      setMatch(nextMatch);
      setMoves(nextMoves);
    } catch (error) {
      setNote(playErrorMessage(error));
    }
  }, [identity]);

  // A match that is not being played is watched slowly: pending waits for the other wallet, active waits for stakes.
  useEffect(() => {
    if (identity === null || identityKey === null) return;
    if (match !== null && match.state === "playing") return;
    let cancelled = false;
    const timer = window.setInterval(() => {
      void readMatch(identity)
        .then((next) => {
          if (!cancelled) setMatch(next);
        })
        .catch(() => undefined);
    }, LOBBY_POLL_MS);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- identity is derived from match.state's own row
  }, [identityKey, match?.state]);

  // The board is polled on the cadence its own turn implies: often while the other side owes a move.
  useEffect(() => {
    if (identity === null || match?.state !== "playing") return;
    let cancelled = false;
    let timer = 0;
    const tick = () => {
      void Promise.all([readMatch(identity), readMatchMoves(identity)])
        .then(([nextMatch, nextMoves]) => {
          if (cancelled) return;
          setMatch(nextMatch);
          setMoves(nextMoves);
          if (isFinished(nextMoves)) return;
          const mine = nextMoves.turn !== null && myColour !== null && nextMoves.turn === myColour;
          timer = window.setTimeout(tick, mine ? OWN_TURN_POLL_MS : OPPONENT_TURN_POLL_MS);
        })
        .catch(() => {
          if (!cancelled) timer = window.setTimeout(tick, 5_000);
        });
    };
    timer = window.setTimeout(tick, 0);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- polling re-arms from its own answer
  }, [identityKey, match?.state, myColour]);

  // --- writing ---------------------------------------------------------------------------------

  const createMatch = useCallback(async () => {
    if (!signer || match !== null) return;
    const address = opponentInput.trim().toLowerCase();
    if (!ADDRESS_PATTERN.test(address)) {
      setNote("An opponent's address is 64 hexadecimal characters.");
      return;
    }
    if (walletAddress === null) return;
    if (address === walletAddress.toLowerCase()) {
      setNote("That is this wallet's own address. A match needs a second wallet.");
      return;
    }
    setBusy("create");
    setNote(null);
    try {
      const matchId = newMatchId();
      const nonce = freshNonce();
      const timestamp = now();
      // A Classic match keeps the `v1` declaration it has always been created with, so a client that knows nothing
      // about rulesets can still join it. Any other ruleset is named in the bytes both players sign.
      const mode = modeChoice === "classic" ? undefined : modeChoice;
      const terms = {
        gameId: CHESS_MATCH_GAME_ID,
        chainId: CHESS_MATCH_CHAIN_ID,
        matchId,
        white: walletAddress.toLowerCase(),
        black: address,
        mode,
        nonce,
        timestamp,
      };
      const proof = await signer(matchDigest(terms));
      const declared = await declareMatch({
        action: "create",
        game_id: terms.gameId,
        chain_id: terms.chainId,
        match_id: matchId,
        white: terms.white,
        black: terms.black,
        ...(mode === undefined ? {} : { mode }),
        nonce,
        timestamp,
        proof: wireProof(proof),
      });
      setMatch(declared);
      setMoves(null);
      setOpponentInput("");
    } catch (error) {
      setNote(playErrorMessage(error));
    } finally {
      setBusy(null);
    }
  }, [signer, match, opponentInput, walletAddress, now, modeChoice]);

  const joinMatch = useCallback(async () => {
    if (!signer || match !== null || !isMatchCode(codeInput)) {
      if (!isMatchCode(codeInput)) setNote("A match code is 16 to 64 letters, digits, - or _.");
      return;
    }
    if (walletAddress === null) return;
    setBusy("join");
    setNote(null);
    try {
      const matchId = normaliseMatchCode(codeInput);
      const read = await readMatch({ gameId: CHESS_MATCH_GAME_ID, chainId: CHESS_MATCH_CHAIN_ID, matchId });
      const me = walletAddress.toLowerCase();
      const colour = colourOfPlayer(read, me);
      // A declaration names both wallets, so this wallet is already `black` in the row it just read. Being named is
      // not the same as there being nothing to sign — see `needsAcceptance`.
      if (colour !== null && !needsAcceptance(read, me)) {
        setMatch(read);
        setNote("That code is a match this wallet is already in. Opening it.");
        return;
      }
      if (read.state !== "pending") {
        setNote("That match is no longer open: it has already been accepted.");
        return;
      }
      // The declaration names both wallets, so the creator is read from the row rather than typed here.
      const nonce = freshNonce();
      const timestamp = now();
      // The ruleset comes from the row: an Anti-Chess match can only be accepted by a signature that names it, and a
      // Classic one is accepted either way — a client that knows no rulesets still signs the message it always did.
      const mode = read.mode === "classic" ? undefined : read.mode;
      const terms = {
        gameId: CHESS_MATCH_GAME_ID,
        chainId: CHESS_MATCH_CHAIN_ID,
        matchId,
        white: read.white,
        black: read.black,
        mode,
        nonce,
        timestamp,
      };
      const proof = await signer(matchDigest(terms));
      const accepted = await declareMatch({
        action: "join",
        game_id: terms.gameId,
        chain_id: terms.chainId,
        match_id: matchId,
        white: terms.white,
        black: terms.black,
        ...(mode === undefined ? {} : { mode }),
        nonce,
        timestamp,
        proof: wireProof(proof),
      });
      setMatch(accepted);
      setMoves(null);
      setCodeInput("");
    } catch (error) {
      setNote(playErrorMessage(error));
    } finally {
      setBusy(null);
    }
  }, [signer, match, codeInput, walletAddress, now]);

  /**
   * Stake: one pre-signed transfer to the opponent, held by the service until the match is decided.
   *
   * The terms come from the node — the payer's nonce, the fee for a 100-unit transfer, and the numbers the transfer
   * has to carry — rather than from this page's opinion. The transfer is signed first, then the binding over its
   * exact bytes, and only then is anything posted: the service verifies both.
   */
  const stake = useCallback(async () => {
    if (!localProvider || !walletAddress || match === null || myColour === null || opponentAddress === null) return;
    setBusy("stake");
    setNote(null);
    const nullifier = crypto.getRandomValues(new Uint8Array(32));
    try {
      const [account, estimate] = await Promise.all([
        fetchAccount(walletAddress),
        estimateTransactionFee(opponentAddress, MATCH_STAKE_UNITS),
      ]);
      const draft = resolveStakeDraft({
        matchId: match.matchId,
        payer: walletAddress.toLowerCase(),
        payee: opponentAddress.toLowerCase(),
      });
      const body = await signMatchStakeWithProvider(localProvider, draft, {
        fee: estimate.fee,
        nonce: account.nonce,
        timestamp: now(),
        nullifier,
        gasLimit: estimate.gasLimit,
        gasPrice: estimate.gasPrice,
      });
      await gamesPost(matchStakePath(CHESS_MATCH_GAME_ID, match.matchId), body);
      // The row is what proves it: a locally "sent" stake is not a held one.
      setMatch(await readMatch({ gameId: CHESS_MATCH_GAME_ID, chainId: CHESS_MATCH_CHAIN_ID, matchId: match.matchId }));
    } catch (error) {
      setNote(playErrorMessage(error));
    } finally {
      nullifier.fill(0);
      setBusy(null);
    }
  }, [localProvider, walletAddress, match, myColour, opponentAddress, now]);

  const begin = useCallback(async () => {
    if (!signer || identity === null || match === null) return;
    setBusy("start");
    setNote(null);
    try {
      const nonce = freshNonce();
      const timestamp = now();
      const played = await startMatch(identity, {
        chain_id: CHESS_MATCH_CHAIN_ID,
        nonce,
        timestamp,
        proof: wireProof(
          await signer(
            startDigest({
              gameId: CHESS_MATCH_GAME_ID,
              chainId: CHESS_MATCH_CHAIN_ID,
              matchId: match.matchId,
              nonce,
              timestamp,
            }),
          ),
        ),
      });
      setMatch(played);
      await refresh();
    } catch (error) {
      setNote(playErrorMessage(error));
    } finally {
      setBusy(null);
    }
  }, [signer, identity, match, now, refresh]);

  const play = useCallback(
    async (move: Move) => {
      if (!signer || identity === null || moves === null || myColour === null) return;
      const ply = moves.plies + 1;
      if (plyColour(ply) !== myColour) {
        setNote("That is not this wallet's move.");
        return;
      }
      setBusy("move");
      setNote(null);
      try {
        const uci = uciOf(move);
        const nonce = freshNonce();
        const timestamp = now();
        const proof = await signer(
          moveDigest({
            gameId: CHESS_MATCH_GAME_ID,
            chainId: CHESS_MATCH_CHAIN_ID,
            matchId: identity.matchId,
            ply,
            move: uci,
            nonce,
            timestamp,
          }),
        );
        await submitMatchMove(identity, {
          chain_id: CHESS_MATCH_CHAIN_ID,
          ply,
          move: uci,
          nonce,
          timestamp,
          proof: wireProof(proof),
        });
        setSelected(null);
        await refresh();
      } catch (error) {
        const code = refusalCode(error);
        setNote(
          code === "not_your_turn" || code === "wrong_ply"
            ? "The service says the transcript has moved on. Reading it again."
            : playErrorMessage(error),
        );
        await refresh();
      } finally {
        setBusy(null);
      }
    },
    [signer, identity, moves, myColour, now, refresh],
  );

  /**
   * File the ending, as a signed event: a resign, or the result this side claims.
   *
   * The payload is the full `result/v1` transcript, so the service can replay the game rather than take a claim on
   * trust, and the event carries a commitment to those exact bytes.
   */
  const fileEvent = useCallback(
    async (kind: "resign" | "result") => {
      if (!signer || match === null || game === null || myColour === null) return;
      const offer = reportOffer(moves, match, myColour);
      if (kind === "result" && offer === null) return;
      setBusy("event");
      setNote(null);
      try {
        const claimed = kind === "resign" ? "unfinished" : offer?.claim === 3 ? "draw" : offer?.claim === 1 ? "win" : "loss";
        const payloadHex = resultPayloadHex({
          game,
          chainId: CHESS_CHAIN_ID,
          day: Math.floor(Date.now() / 86_400_000),
          playerSide: sideOf(myColour),
          claimed,
          // The ruleset the board was played under: the encoder refuses a variant the game's own start disagrees with,
          // and the service refuses a payload whose version does not match the match it settles.
          variant: MODE_RULES[match.mode].variant,
        });
        const commitment = stateCommitment(
          CHESS_MATCH_GAME_ID,
          CHESS_MATCH_CHAIN_ID,
          match.matchId,
          payloadHex,
        );
        const nonce = freshNonce();
        const timestamp = now();
        const proof = await signer(
          eventDigest({
            kind,
            gameId: CHESS_MATCH_GAME_ID,
            chainId: CHESS_MATCH_CHAIN_ID,
            matchId: match.matchId,
            commitment,
            white: match.white,
            black: match.black,
            side: sideOf(myColour),
            nonce,
            timestamp,
          }),
        );
        const answered = await submitSignedEvent({
          game_id: CHESS_MATCH_GAME_ID,
          chain_id: CHESS_MATCH_CHAIN_ID,
          match_id: match.matchId,
          kind,
          side: sideOf(myColour),
          payload: payloadHex,
          state_commitment: bytesToHex(commitment),
          white: match.white,
          black: match.black,
          nonce,
          timestamp,
          proofs: [wireProof(proof)],
        });
        setFiled(answered.authenticated ? (answered.outcome ?? "recorded") : null);
        if (!answered.authenticated) setNote("The service did not authenticate that signature.");
        setResignOpen(false);
        await refresh();
      } catch (error) {
        const code = refusalCode(error);
        setNote(
          code === "event_already_recorded"
            ? "Somebody already reported this game."
            : playErrorMessage(error),
        );
      } finally {
        setBusy(null);
      }
    },
    [signer, match, game, myColour, moves, now, refresh],
  );

  const onSquare = useCallback(
    (square: number) => {
      if (position === null || !myTurn || busy !== null) return;
      if (selected !== null) {
        const candidates = playableMoves(position).filter(
          (candidate) => candidate.from === selected && candidate.to === square,
        );
        if (candidates.length > 1) {
          setPromotion({ from: selected, to: square });
          return;
        }
        if (candidates.length === 1) {
          void play(candidates[0]);
          return;
        }
      }
      const piece = position.squares[square];
      setSelected(piece !== 0 && playableMoves(position).some((move) => move.from === square) ? square : null);
    },
    [position, myTurn, busy, selected, play],
  );

  const commitPromotion = useCallback(
    (code: Promotion) => {
      if (promotion === null) return;
      setPromotion(null);
      void play({ from: promotion.from, to: promotion.to, promotion: code });
    },
    [promotion, play],
  );

  const copyCode = useCallback(() => {
    if (match === null) return;
    void navigator.clipboard
      .writeText(formatMatchCode(match.matchId))
      .then(() => {
        setCopied(true);
        window.setTimeout(() => setCopied(false), 2_000);
      })
      .catch(() => setNote("This browser would not let the page copy. Select the code and copy it."));
  }, [match]);

  // --- rendering -------------------------------------------------------------------------------

  const unlocked = sessionState === "unlocked" && localProvider !== null;
  // The lobby is rendered in two places — under the board and at its own address — and only the first one needs to
  // say that the second exists. A link to the page you are already on is noise.
  const onOwnPage = (usePathname() ?? "").endsWith("/pvp");
  const stateSentence = match === null ? null : matchStateSentence(match, myColour);
  const offer = reportOffer(moves, match, myColour ?? "white");
  const winner = winnerOf(moves);
  const waitingForOpponent = match !== null && match.state === "pending";

  if (!unlocked) {
    return (
      <div className="mx-auto w-full max-w-3xl">
        <div className="border border-platinum/15 bg-ink-black/40 p-6">
          <p className="flex items-center gap-2 font-mono text-[10px] uppercase tracking-[0.16em] text-cyan-glow">
            <LockKeyhole aria-hidden="true" className="h-3.5 w-3.5" />
            Two players
          </p>
          <p className="mt-3 text-sm leading-7 text-platinum/70">
            A match between two wallets is signed by your key: the declaration, the stake, every move and the result.
            Unlock your vault — <span className="text-platinum">Vault login</span> in the header — and come back to
            this page.
          </p>
          <button
            type="button"
            onClick={onLeave}
            className="mt-5 min-h-11 border border-platinum/20 px-4 font-mono text-[10px] uppercase tracking-[0.14em] text-platinum transition-colors hover:border-cyan-glow hover:text-cyan-glow focus:outline-none focus:ring-2 focus:ring-cyan-glow"
          >
            Back to the solo board
          </button>
        </div>
      </div>
    );
  }

  return (
    <div className="mx-auto w-full max-w-6xl">
      <div className="grid gap-8 lg:grid-cols-[34rem_minmax(0,1fr)] lg:items-start lg:gap-12">
        <div className="w-full min-w-0 max-w-[34rem]">
          {position === null ? (
            <div className="flex aspect-square w-full items-center justify-center border border-dashed border-platinum/20">
              <p className="max-w-xs px-6 text-center font-mono text-[11px] leading-6 tracking-[0.06em] text-platinum-muted">
                {match === null
                  ? "No match yet. Create one and share the code, or join with a code somebody gave you."
                  : "Reading the game…"}
              </p>
            </div>
          ) : (
            <ChessBoard
              position={position}
              selected={selected}
              moves={boardMoves}
              lastMove={lastMove}
              inCheck={!finished && (match?.mode ?? modeChoice) === "classic" && isInCheck(position)}
              disabled={!myTurn || busy !== null || finished}
              onSquare={onSquare}
            />
          )}

          {promotion !== null ? (
            <div className="mt-4 border border-cyan-glow/30 bg-cyan-glow/[0.04] p-4">
              <p className="font-mono text-[10px] uppercase tracking-[0.16em] text-cyan-glow">
                Promote {squareName(promotion.from)}–{squareName(promotion.to)} to
              </p>
              <div className="mt-3 flex flex-wrap gap-2">
                {promotionOptions(match?.mode ?? modeChoice).map((code) => (
                  <button
                    key={code}
                    type="button"
                    onClick={() => commitPromotion(code)}
                    className="min-h-11 border border-platinum/20 px-4 font-mono text-[10px] uppercase tracking-[0.14em] text-platinum transition-colors hover:border-cyan-glow hover:text-cyan-glow focus:outline-none focus:ring-2 focus:ring-cyan-glow"
                  >
                    {promotionName(code)}
                  </button>
                ))}
              </div>
            </div>
          ) : null}

          {position !== null ? (
            <p role="status" aria-live="polite" className="mt-5 font-mono text-xs leading-6 tracking-[0.06em] text-platinum/80">
              {statusSentence({ verified: moves?.verified === true, finished, winner, myColour, myTurn, busy })}
            </p>
          ) : null}
        </div>

        <div className="w-full divide-y divide-platinum/10 border-y border-platinum/15 lg:pr-20">
          <Strip label="Wallet">
            <p className="font-mono text-[11px] text-platinum">{walletAddress ? shortAddress(walletAddress) : "—"}</p>
            <p className="mt-2 text-xs leading-5 text-platinum-muted">
              {myColour === null
                ? "Neither player of a match yet."
                : `You are ${myColour === "white" ? "White" : "Black"} in this match. Both players sign every step.`}
            </p>
          </Strip>

          {match === null ? (
            <>
              <Strip label="Play a person">
                <div role="tablist" aria-label="How to start a match" className="flex border border-platinum/20">
                  {(["create", "join"] as const).map((option) => (
                    <button
                      key={option}
                      role="tab"
                      type="button"
                      aria-selected={pane === option}
                      onClick={() => {
                        setPane(option);
                        setNote(null);
                      }}
                      className={[
                        "min-h-11 flex-1 font-mono text-[10px] uppercase tracking-[0.14em] transition-colors",
                        pane === option
                          ? "bg-cyan-glow/10 text-cyan-glow"
                          : "text-platinum-muted hover:text-platinum",
                      ].join(" ")}
                    >
                      {option === "create" ? "Create" : "Join"}
                    </button>
                  ))}
                </div>

                {pane === "create" ? (
                  <div className="mt-4 space-y-3">
                    <label className="block">
                      <span className="font-mono text-[10px] uppercase tracking-[0.14em] text-platinum-muted">
                        Opponent&rsquo;s address
                      </span>
                      <input
                        value={opponentInput}
                        onChange={(event) => setOpponentInput(event.target.value)}
                        spellCheck={false}
                        autoComplete="off"
                        placeholder="64 hexadecimal characters"
                        className="mt-2 min-h-11 w-full border border-platinum/20 bg-ink-black/60 px-3 font-mono text-[11px] text-platinum placeholder:text-platinum-muted/60 focus:border-cyan-glow focus:outline-none focus:ring-1 focus:ring-cyan-glow"
                      />
                    </label>
                    <div>
                      <span className="font-mono text-[10px] uppercase tracking-[0.14em] text-platinum-muted">
                        Ruleset
                      </span>
                      <div role="radiogroup" aria-label="Ruleset" className="mt-2 grid grid-cols-2 gap-2">
                        {(["classic", "anti"] as const).map((option) => (
                          <button
                            key={option}
                            role="radio"
                            type="button"
                            aria-checked={modeChoice === option}
                            onClick={() => setModeChoice(option)}
                            className={[
                              "min-h-11 border px-3 text-left font-mono text-[10px] uppercase tracking-[0.12em] transition-colors focus:outline-none focus:ring-2 focus:ring-cyan-glow",
                              modeChoice === option
                                ? "border-cyan-glow/60 bg-cyan-glow/10 text-cyan-glow"
                                : "border-platinum/20 text-platinum-muted hover:border-platinum/40 hover:text-platinum",
                            ].join(" ")}
                          >
                            {MODE_RULES[option].name}
                          </button>
                        ))}
                      </div>
                      <p className="mt-2 text-xs leading-5 text-platinum-muted">
                        {MODE_RULES[modeChoice].seal}. {MODE_RULES[modeChoice].win}
                      </p>
                      <p className="mt-1 text-xs leading-5 text-platinum-muted">
                        The ruleset is signed before the first move, so it is part of the match, not a setting.
                      </p>
                    </div>
                    <p className="text-xs leading-5 text-platinum-muted">
                      You are White. The match is created the moment you sign, and the code it returns is what the
                      other wallet needs — 100 base units each, held until the game is decided.
                    </p>
                    <button
                      type="button"
                      onClick={() => void createMatch()}
                      disabled={busy !== null || opponentInput.trim().length === 0}
                      className="flex min-h-11 w-full items-center justify-center gap-2 border border-cyan-glow/60 bg-cyan-glow/10 px-4 font-mono text-[10px] uppercase tracking-[0.14em] text-cyan-glow transition-colors hover:bg-cyan-glow/20 disabled:cursor-not-allowed disabled:opacity-50 focus:outline-none focus:ring-2 focus:ring-cyan-glow"
                    >
                      {busy === "create" ? <Loader2 aria-hidden="true" className="h-3.5 w-3.5 animate-spin" /> : null}
                      Create a match
                    </button>
                  </div>
                ) : (
                  <div className="mt-4 space-y-3">
                    <label className="block">
                      <span className="font-mono text-[10px] uppercase tracking-[0.14em] text-platinum-muted">
                        Match code
                      </span>
                      <input
                        value={codeInput}
                        onChange={(event) => setCodeInput(event.target.value)}
                        spellCheck={false}
                        autoComplete="off"
                        placeholder="a1b2 c3d4 e5f6 a7b8"
                        className="mt-2 min-h-11 w-full border border-platinum/20 bg-ink-black/60 px-3 font-mono text-[11px] tracking-[0.12em] text-platinum placeholder:text-platinum-muted/60 focus:border-cyan-glow focus:outline-none focus:ring-1 focus:ring-cyan-glow"
                      />
                    </label>
                    <p className="text-xs leading-5 text-platinum-muted">
                      You are Black. The wallet that created the match is read from the service, so the code is the
                      only thing you need to type.
                    </p>
                    <button
                      type="button"
                      onClick={() => void joinMatch()}
                      disabled={busy !== null || normaliseMatchCode(codeInput).length === 0}
                      className="flex min-h-11 w-full items-center justify-center gap-2 border border-cyan-glow/60 bg-cyan-glow/10 px-4 font-mono text-[10px] uppercase tracking-[0.14em] text-cyan-glow transition-colors hover:bg-cyan-glow/20 disabled:cursor-not-allowed disabled:opacity-50 focus:outline-none focus:ring-2 focus:ring-cyan-glow"
                    >
                      {busy === "join" ? <Loader2 aria-hidden="true" className="h-3.5 w-3.5 animate-spin" /> : null}
                      Join a match
                    </button>
                  </div>
                )}
                {onOwnPage ? null : (
                  <p className="mt-4 border-t border-platinum/10 pt-3 text-xs leading-5 text-platinum-muted">
                    The same match has{" "}
                    <Link
                      href={`/games/${gameId}/pvp`}
                      className="text-cyan-glow underline decoration-cyan-glow/40 underline-offset-4 hover:decoration-cyan-glow focus:outline-none focus:ring-2 focus:ring-cyan-glow"
                    >
                      its own page
                    </Link>
                    , for a second screen or a link to send.
                  </p>
                )}
              </Strip>
            </>
          ) : (
            <>
              <Strip label="Match">
                <div className="flex items-start justify-between gap-3">
                  <div className="min-w-0">
                    <p className="font-mono text-[11px] tracking-[0.12em] text-platinum">
                      {formatMatchCode(match.matchId)}
                    </p>
                    <p className="mt-2 text-xs leading-5 text-platinum-muted">
                      {stateSentence}
                      {waitingForOpponent ? " Send the code to the other wallet." : ""}
                    </p>
                  </div>
                  <button
                    type="button"
                    onClick={copyCode}
                    aria-label="Copy the match code"
                    className="flex min-h-9 shrink-0 items-center gap-1.5 border border-platinum/20 px-2.5 font-mono text-[9px] uppercase tracking-[0.12em] text-platinum-muted transition-colors hover:border-cyan-glow hover:text-cyan-glow focus:outline-none focus:ring-2 focus:ring-cyan-glow"
                  >
                    {copied ? (
                      <Check aria-hidden="true" className="h-3 w-3" />
                    ) : (
                      <Copy aria-hidden="true" className="h-3 w-3" />
                    )}
                    {copied ? "Copied" : "Copy"}
                  </button>
                </div>
                {opponentAddress !== null ? (
                  <p className="mt-3 font-mono text-[10px] text-platinum-muted">
                    Ruleset {MODE_RULES[match.mode].name}
                  </p>
                ) : (
                  <p className="mt-3 font-mono text-[10px] text-platinum-muted">
                    Ruleset {MODE_RULES[match.mode].name}
                  </p>
                )}
                {opponentAddress !== null ? (
                  <p className="mt-1 font-mono text-[10px] text-platinum-muted">
                    Opponent {shortAddress(opponentAddress)}
                    {myColour !== null ? ` · you are ${myColour === "white" ? "White" : "Black"}` : ""}
                  </p>
                ) : null}
              </Strip>

              <Strip label="Stake">
                <p className="text-xs leading-6 text-platinum-muted">
                  {MATCH_STAKE_UNITS} base units from each wallet, signed now and held by the service. The loser&rsquo;s
                  transfer is the winner&rsquo;s payout; nothing moves until the game is decided.
                </p>
                <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.12em] text-platinum">
                  Yours: {myColour === null ? "—" : (stakeOf(match, myColour) ?? "not signed")}
                </p>
                {myColour !== null && stakeOf(match, myColour) === null && match.state === "active" ? (
                  <button
                    type="button"
                    onClick={() => void stake()}
                    disabled={busy !== null}
                    className="mt-3 flex min-h-11 w-full items-center justify-center gap-2 border border-cyan-glow/60 bg-cyan-glow/10 px-4 font-mono text-[10px] uppercase tracking-[0.14em] text-cyan-glow transition-colors hover:bg-cyan-glow/20 disabled:cursor-not-allowed disabled:opacity-50 focus:outline-none focus:ring-2 focus:ring-cyan-glow"
                  >
                    {busy === "stake" ? <Loader2 aria-hidden="true" className="h-3.5 w-3.5 animate-spin" /> : null}
                    Sign the stake
                  </button>
                ) : null}
                {match.state === "active" && bothStakesHeld(match) ? (
                  <button
                    type="button"
                    onClick={() => void begin()}
                    disabled={busy !== null}
                    className="mt-3 flex min-h-11 w-full items-center justify-center gap-2 border border-cyan-glow/60 bg-cyan-glow/10 px-4 font-mono text-[10px] uppercase tracking-[0.14em] text-cyan-glow transition-colors hover:bg-cyan-glow/20 disabled:cursor-not-allowed disabled:opacity-50 focus:outline-none focus:ring-2 focus:ring-cyan-glow"
                  >
                    {busy === "start" ? <Loader2 aria-hidden="true" className="h-3.5 w-3.5 animate-spin" /> : null}
                    Start the game
                  </button>
                ) : null}
              </Strip>

              {match.state === "playing" && game !== null ? (
                <Strip label="Ending">
                  {offer !== null && filed === null ? (
                    <button
                      type="button"
                      onClick={() => void fileEvent("result")}
                      disabled={busy !== null}
                      className="flex min-h-11 w-full items-center justify-center border border-cyan-glow/60 bg-cyan-glow/10 px-4 font-mono text-[10px] uppercase tracking-[0.14em] text-cyan-glow transition-colors hover:bg-cyan-glow/20 disabled:cursor-not-allowed disabled:opacity-50 focus:outline-none focus:ring-2 focus:ring-cyan-glow"
                    >
                      {offer.label}
                    </button>
                  ) : (
                    <p className="text-xs leading-5 text-platinum-muted">
                      {filed !== null
                        ? `Filed. The service recorded ${filed.replace("_", " ")}.`
                        : "Only a decided game can be reported."}
                    </p>
                  )}

                  {!finished && filed === null ? (
                    <>
                      <button
                        type="button"
                        onClick={() => setResignOpen(true)}
                        disabled={busy !== null}
                        className="mt-3 flex min-h-11 w-full items-center justify-center gap-2 border border-platinum/20 px-4 font-mono text-[10px] uppercase tracking-[0.14em] text-platinum transition-colors hover:border-amber-300/70 hover:text-amber-200 disabled:cursor-not-allowed disabled:opacity-50 focus:outline-none focus:ring-2 focus:ring-cyan-glow"
                      >
                        <RotateCcw aria-hidden="true" className="h-3.5 w-3.5" />
                        Resign
                      </button>
                      {resignOpen ? (
                        <div className="mt-3 border border-amber-300/40 bg-amber-300/[0.06] p-3">
                          <p className="text-xs leading-5 text-amber-100/90">
                            The result is recorded and the loser&rsquo;s stake is paid to the winner. This cannot be
                            undone.
                          </p>
                          <div className="mt-3 flex gap-2">
                            <button
                              type="button"
                              onClick={() => void fileEvent("resign")}
                              disabled={busy !== null}
                              className="min-h-10 flex-1 border border-amber-300/60 px-3 font-mono text-[10px] uppercase tracking-[0.12em] text-amber-200 transition-colors hover:bg-amber-300/15 focus:outline-none focus:ring-2 focus:ring-cyan-glow"
                            >
                              Resign the game
                            </button>
                            <button
                              type="button"
                              onClick={() => setResignOpen(false)}
                              className="min-h-10 px-3 font-mono text-[10px] uppercase tracking-[0.12em] text-platinum-muted transition-colors hover:text-platinum focus:outline-none focus:ring-2 focus:ring-cyan-glow"
                            >
                              Keep playing
                            </button>
                          </div>
                        </div>
                      ) : null}
                    </>
                  ) : null}
                </Strip>
              ) : null}
            </>
          )}

          {note !== null ? (
            <Strip label="Report">
              <p role="alert" className="text-xs leading-6 text-amber-200/90">
                {note}
              </p>
            </Strip>
          ) : null}

          <Strip label="Another match">
            <p className="text-xs leading-5 text-platinum-muted">
              A match is a fixed pairing: once one exists in this tab it is the one on the board. Opening this page in
              a fresh tab clears it.
            </p>
            <button
              type="button"
              onClick={onLeave}
              className="mt-3 min-h-11 w-full border border-platinum/20 px-4 font-mono text-[10px] uppercase tracking-[0.14em] text-platinum transition-colors hover:border-cyan-glow hover:text-cyan-glow focus:outline-none focus:ring-2 focus:ring-cyan-glow"
            >
              Back to the solo board
            </button>
          </Strip>
        </div>
      </div>
    </div>
  );
}

/** Chess's chain, re-exported so this module names the match's chain in one place. */
const CHESS_MATCH_CHAIN_ID = CHESS_CHAIN_ID;

function statusSentence(input: {
  verified: boolean;
  finished: boolean;
  winner: MatchColour | "draw" | null;
  myColour: MatchColour | null;
  myTurn: boolean;
  busy: string | null;
}): string {
  if (input.busy === "move") return "Signing and sending your move…";
  if (!input.verified) return "The service has not confirmed this transcript, so no board is drawn from it.";
  if (input.finished) {
    if (input.winner === "draw") return "Draw. Neither stake is collected.";
    if (input.myColour === null || input.winner === null) return "Finished.";
    return input.winner === input.myColour ? "You won." : "You lost.";
  }
  return input.myTurn ? "Your move." : "Their move.";
}

function shortAddress(address: string): string {
  return address.length <= 18 ? address : `${address.slice(0, 10)}…${address.slice(-6)}`;
}

function Strip({ label, children }: { readonly label: string; readonly children: React.ReactNode }) {
  return (
    <section className="py-5">
      <h2 className="font-mono text-[10px] uppercase tracking-[0.16em] text-platinum-muted">{label}</h2>
      <div className="mt-3">{children}</div>
    </section>
  );
}
