"use client";

import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import { fetchAppChainOverview } from "@/lib/appchains";
import type { AppChainSummary } from "@/lib/appchains.types";
import { providerSigner, type GameAdminSigner } from "@/lib/games-admin-signing";
import { builtinGameForCatalogId, verifierTargetGameId } from "@/lib/builtin-games";
import {
  fetchCatalogGame,
  fetchChainGames,
  fetchGameHistory,
  fetchPool,
  fetchVerifierVersions,
  hasConfiguration,
  latestVerifier,
} from "@/lib/games-portal";
import type {
  AuditEntryRecord,
  CatalogGameRecord,
  PoolViewRecord,
  VerifierVersionRecord,
} from "@/lib/games-portal.types";
import {
  logoutGamesSession,
  requestGamesChallenge,
  sessionEndingReason,
  sessionRemainingSeconds,
  signInRefusal,
  verifyGamesChallenge,
  type GamesSession,
} from "@/lib/games-session";
import { isGamesApiError, isSessionExpired } from "@/lib/games-transport";
import { useWalletSession } from "@/components/wallet/WalletSessionProvider";

/**
 * Everything the twelve steps read and change, in one place.
 *
 * The rule this file exists to enforce: every fact a step displays comes from the service, and every fact that
 * is *not* from the service is either a local draft or explicitly marked as unknown. Nothing here remembers that
 * an action succeeded — after a write it re-reads the record the service now holds, so a refresh and a second
 * tab agree with it.
 */

export type SessionPhase = "signed-out" | "signing" | "live" | "expired";

export interface PortalContextValue {
  walletAddress: string | null;
  walletState: "checking" | "none" | "locked" | "unlocked";
  signer: GameAdminSigner | null;

  session: GamesSession | null;
  phase: SessionPhase;
  sessionError: string | null;
  sessionSecondsLeft: number;
  signIn: () => Promise<void>;
  signOut: () => Promise<void>;

  chains: AppChainSummary[];
  chainsLoading: boolean;
  chainsError: string | null;
  chainId: number | null;
  chain: AppChainSummary | null;
  selectChain: (chainId: number | null) => void;
  /** The ledger's answer compared with the connected address: true, false, or null while unknowable. */
  ownsChain: boolean | null;
  ownershipNote: string;

  games: CatalogGameRecord[];
  gameId: string | null;
  game: CatalogGameRecord | null;
  selectGame: (gameId: string | null) => void;
  history: AuditEntryRecord[];
  configured: boolean;
  verifier: VerifierVersionRecord | null;
  versions: VerifierVersionRecord[];
  catalogLoading: boolean;
  catalogError: string | null;
  /**
   * The owner's catalog is read with the wallet session, and there is no live one. No games are shown, and no
   * step may say a game does not exist: "nobody has told this page who you are" is not "you have nothing".
   */
  catalogUnauthenticated: boolean;
  /**
   * The id this game's pool is filed under, and why it cannot be named when it cannot be.
   *
   * A built-in game's pool lives under its runtime identity, not the listing it is published as, and the service
   * resolves a pool path through the catalog — so the wrong id is not a type error, it is a `404 no such game`
   * that reads as "this game has no pool". `poolIdProblem` is that case, said out loud.
   */
  poolGameId: string | null;
  poolIdProblem: string | null;
  pool: PoolViewRecord | null;
  poolLoading: boolean;
  poolError: string | null;
  reloadPool: () => void;
  /** Take the pool a write returned: a claim's reply is the pool after the deposit. */
  adoptPool: (view: PoolViewRecord) => void;
  reload: () => Promise<void>;
  adoptGame: (game: CatalogGameRecord) => void;
  adoptVerifier: (verifier: VerifierVersionRecord) => void;
}

const PortalContext = createContext<PortalContextValue | null>(null);

const ADDRESS_PATTERN = /^[0-9a-f]{64}$/;

export function PortalProvider({
  children,
  initialChainId,
  initialGameId,
  onChainSelected,
  onGameSelected,
}: {
  children: ReactNode;
  initialChainId: number | null;
  initialGameId: string | null;
  onChainSelected: (chainId: number | null) => void;
  onGameSelected: (gameId: string | null, chainId?: number | null) => void;
}) {
  const { walletAddress, sessionState, localProvider } = useWalletSession();

  const [session, setSession] = useState<GamesSession | null>(null);
  const [phase, setPhase] = useState<SessionPhase>("signed-out");
  const [sessionError, setSessionError] = useState<string | null>(null);
  const [clock, setClock] = useState(() => Math.floor(Date.now() / 1000));

  const [chains, setChains] = useState<AppChainSummary[]>([]);
  const [chainsLoading, setChainsLoading] = useState(true);
  const [chainsError, setChainsError] = useState<string | null>(null);

  const [chainId, setChainId] = useState<number | null>(initialChainId);
  const [games, setGames] = useState<CatalogGameRecord[]>([]);
  const [gameId, setGameId] = useState<string | null>(initialGameId);
  const [game, setGame] = useState<CatalogGameRecord | null>(null);
  const [history, setHistory] = useState<AuditEntryRecord[]>([]);
  const [versions, setVersions] = useState<VerifierVersionRecord[]>([]);
  const [pool, setPool] = useState<PoolViewRecord | null>(null);
  const [poolLoading, setPoolLoading] = useState(false);
  const [poolError, setPoolError] = useState<string | null>(null);
  const [poolReloadToken, setPoolReloadToken] = useState(0);
  const [catalogLoading, setCatalogLoading] = useState(false);
  const [catalogError, setCatalogError] = useState<string | null>(null);
  const [catalogUnauthenticated, setCatalogUnauthenticated] = useState(false);
  const [reloadToken, setReloadToken] = useState(0);

  const signer = useMemo<GameAdminSigner | null>(
    () => (localProvider ? providerSigner(localProvider) : null),
    [localProvider],
  );

  // A session expires while the page is open. Ticking keeps the countdown honest; the service is still the one
  // that refuses an expired token, and this only decides what the page says before it does.
  useEffect(() => {
    const timer = window.setInterval(() => setClock(Math.floor(Date.now() / 1000)), 15_000);
    return () => window.clearInterval(timer);
  }, []);

  useEffect(() => {
    if (session && session.expiresAt <= clock && phase === "live") setPhase("expired");
  }, [clock, phase, session]);

  const signIn = useCallback(async () => {
    setSessionError(null);
    const address = walletAddress;
    if (!signer || !address || !ADDRESS_PATTERN.test(address)) {
      setSessionError("Unlock the browser wallet first: the challenge is signed with its key.");
      return;
    }
    setPhase("signing");
    try {
      const challenge = await requestGamesChallenge(address);
      const created = await verifyGamesChallenge(challenge, signer);
      setSession(created);
      setPhase("live");
    } catch (error) {
      setPhase("signed-out");
      setSessionError(
        // The rewards wallet is refused before a signature is ever checked, and the service's sentence for it
        // reads like a fault. This says what the developer can do about it; every other refusal keeps the
        // service's own words.
        signInRefusal(error) ??
          (isGamesApiError(error)
            ? error.message
            : error instanceof Error
              ? error.message
              : "The sign-in could not be completed."),
      );
    }
  }, [signer, walletAddress]);

  const signOut = useCallback(async () => {
    const token = session?.token;
    setSession(null);
    setPhase("signed-out");
    setSessionError(null);
    if (!token) return;
    try {
      await logoutGamesSession(token);
    } catch {
      // The token is gone from this tab either way; a failed revocation is the service's to report, not a
      // reason to keep showing a session nobody holds.
    }
  }, [session]);

  /**
   * The service refused the session: it expired or was revoked, and the page must stop pretending otherwise.
   *
   * Dropping it here is what makes the catalog effects re-run without a token, where they say they cannot tell
   * rather than asking a question whose answer they would have to dress up. The service is the authority on
   * whether a session is live — this only reacts to its answer.
   */
  const endSession = useCallback((message: string) => {
    setSession(null);
    setPhase("signed-out");
    setSessionError(message);
    setCatalogUnauthenticated(true);
  }, []);

  /**
   * Locking the wallet, or unlocking a different one, ends the session at once.
   *
   * This is the same fence the service would apply later, moved to the moment the key goes away: `lock()` wipes
   * it immediately, and a lock asked for during a signature is held until `endSigning()` wipes it — both arrive
   * here as "not unlocked", so a session never outlives the key it names, and a deferred lock ends it as surely
   * as a click does. Ending it on the spot is what makes step 1 ask for the challenge again instead of showing a
   * session the page could no longer prove.
   */
  useEffect(() => {
    const reason = sessionEndingReason(session, {
      unlocked: sessionState === "unlocked",
      address: walletAddress,
    });
    if (!session || !reason) return;
    const { token } = session;
    endSession(reason);
    // The token is revoked rather than only forgotten: a copy would otherwise outlive the key that was issued
    // it. The service answers the same way whether or not the token was live, so a failure here is not worth a
    // message — and it must not keep the page showing a session nobody holds.
    void logoutGamesSession(token).catch(() => undefined);
  }, [endSession, session, sessionState, walletAddress]);

  useEffect(() => {
    const controller = new AbortController();
    setChainsLoading(true);
    setChainsError(null);
    fetchAppChainOverview(controller.signal)
      .then((overview) => {
        setChains(overview.chains);
        setChainsLoading(false);
      })
      .catch((error) => {
        if (controller.signal.aborted) return;
        setChainsError(error instanceof Error ? error.message : "The AppChain list could not be read.");
        setChainsLoading(false);
      });
    return () => controller.abort();
  }, []);

  // Chain games and the selected game's record, audit trail and verifier versions, all re-read together so a
  // step can never show a record from one moment beside an audit trail from another.
  //
  // Both of these are the owner's view of the catalog, so both carry the wallet session. With no session the
  // page does not ask at all: the service would answer `401` and the page would have to turn that into words,
  // and the wrong words are "no games yet".
  const sessionToken = session?.token ?? null;

  useEffect(() => {
    if (chainId === null) {
      setGames([]);
      setCatalogUnauthenticated(false);
      return;
    }
    if (!sessionToken) {
      setGames([]);
      setCatalogError(null);
      setCatalogUnauthenticated(true);
      setCatalogLoading(false);
      return;
    }
    const controller = new AbortController();
    setCatalogLoading(true);
    setCatalogUnauthenticated(false);
    fetchChainGames(chainId, { sessionToken, signal: controller.signal })
      .then((rows) => {
        if (controller.signal.aborted) return;
        setGames(rows);
        setCatalogError(null);
      })
      .catch((error) => {
        if (controller.signal.aborted) return;
        // A read that failed is not an absence: the rows are cleared so nothing from an earlier moment is
        // shown beside the refusal, and the reason is the one the service gave.
        setGames([]);
        if (isSessionExpired(error)) {
          endSession("The wallet session ended. Sign in again to see your games.");
          return;
        }
        setCatalogError(error instanceof Error ? error.message : "The catalog could not be read.");
      })
      .finally(() => {
        if (!controller.signal.aborted) setCatalogLoading(false);
      });
    return () => controller.abort();
  }, [chainId, reloadToken, sessionToken, endSession]);

  useEffect(() => {
    if (!gameId) {
      setGame(null);
      setHistory([]);
      setVersions([]);
      return;
    }
    if (!sessionToken) {
      setGame(null);
      setHistory([]);
      setVersions([]);
      setCatalogUnauthenticated(true);
      setCatalogLoading(false);
      return;
    }
    const controller = new AbortController();
    setCatalogLoading(true);
    setCatalogUnauthenticated(false);
    Promise.all([
      fetchCatalogGame(gameId, { sessionToken, signal: controller.signal }),
      fetchGameHistory(gameId, { sessionToken, signal: controller.signal }),
    ])
      // The verifier registry knows a built-in game by its derived identity, not by its catalog id, so the
      // record is read first: this is the one place the two ids are connected, and doing it here keeps every
      // step below agreeing about which game it is looking at.
      .then(async ([record, trail]) => {
        const target = verifierTargetGameId(record) ?? gameId;
        const verifierVersions = await fetchVerifierVersions(target, controller.signal);
        return [record, trail, verifierVersions] as const;
      })
      .then(([record, trail, verifierVersions]) => {
        if (controller.signal.aborted) return;
        setGame(record);
        setHistory(trail);
        setVersions(verifierVersions);
        setCatalogError(null);
      })
      .catch((error) => {
        if (controller.signal.aborted) return;
        setGame(null);
        setHistory([]);
        setVersions([]);
        if (isSessionExpired(error)) {
          endSession("The wallet session ended. Sign in again to see your games.");
          return;
        }
        setCatalogError(error instanceof Error ? error.message : "The game could not be read.");
      })
      .finally(() => {
        if (!controller.signal.aborted) setCatalogLoading(false);
      });
    return () => controller.abort();
  }, [gameId, reloadToken, sessionToken, endSession]);

  /**
   * Which id the pool read asks about.
   *
   * `verifierTargetGameId` returns `null` when a built-in's record carries a chain its table does not name, and
   * falling back to the catalog id in that case would ask about a row the pool never uses: the answer would be
   * `404 no such game`, which the page would have to show as "no pool yet". The mismatch is a fact worth saying.
   */
  const poolTarget = useMemo<{ id: string | null; problem: string | null }>(() => {
    if (!game) return { id: null, problem: null };
    const builtin = builtinGameForCatalogId(game.gameId);
    if (!builtin) return { id: game.gameId, problem: null };
    const runtimeId = verifierTargetGameId(game);
    if (runtimeId) return { id: runtimeId, problem: null };
    return {
      id: null,
      problem: `The catalog record says chain ${game.chainId ?? "not reported"}, but ${builtin.label} is filed on chain #${builtin.chainId} under ${builtin.registryGameId}. This page cannot name the pool to read from that record.`,
    };
  }, [game]);

  const poolGameId = poolTarget.id;

  // The pool is public, so this read never carries the session and never expires with it — but it is still a read
  // that can fail, and `poolError` is what the step shows instead of an empty set of books. `reloadToken` is a
  // dependency so adopting a game (which bumps it) re-reads the pool the record now belongs to.
  useEffect(() => {
    if (poolTarget.problem) {
      setPool(null);
      setPoolLoading(false);
      setPoolError(poolTarget.problem);
      return;
    }
    if (!poolGameId) {
      setPool(null);
      setPoolLoading(false);
      setPoolError(null);
      return;
    }
    const controller = new AbortController();
    setPoolLoading(true);
    fetchPool(poolGameId, controller.signal)
      .then((view) => {
        if (controller.signal.aborted) return;
        setPool(view);
        setPoolError(null);
      })
      .catch((error) => {
        if (controller.signal.aborted) return;
        setPool(null);
        setPoolError(error instanceof Error ? error.message : "The pool could not be read.");
      })
      .finally(() => {
        if (!controller.signal.aborted) setPoolLoading(false);
      });
    return () => controller.abort();
  }, [poolGameId, poolTarget.problem, reloadToken, poolReloadToken]);

  const selectChain = useCallback(
    (next: number | null) => {
      setChainId(next);
      setGameId(null);
      setGame(null);
      // One event, one URL write. `onChainSelected` already records that the game is gone; asking twice made the
      // second write rebuild the query from a URL the first replace had not yet applied, and drop the chain.
      onChainSelected(next);
    },
    [onChainSelected],
  );

  const selectGame = useCallback(
    (next: string | null) => {
      setGameId(next);
      onGameSelected(next);
    },
    [onGameSelected],
  );

  const reload = useCallback(async () => {
    setReloadToken((token) => token + 1);
  }, []);

  /** Re-read one pool without re-reading the catalog: a claim changes money, not the record. */
  const reloadPool = useCallback(() => {
    setPoolReloadToken((token) => token + 1);
  }, []);

  /**
   * The pool a write returned, taken as it stands.
   *
   * A claim answers with the row the service now keeps, so re-reading would ask the same question twice and could
   * answer it from a later moment than the one the developer is reading about.
   */
  const adoptPool = useCallback((view: PoolViewRecord) => {
    setPool(view);
    setPoolError(null);
  }, []);

  const adoptGame = useCallback(
    (next: CatalogGameRecord) => {
      setGame(next);
      setGames((rows) => {
        const known = rows.some((row) => row.gameId === next.gameId);
        return known ? rows.map((row) => (row.gameId === next.gameId ? next : row)) : [...rows, next];
      });
      setGameId(next.gameId);
      if (next.chainId !== null) setChainId(next.chainId);
      onGameSelected(next.gameId, next.chainId);
      // The audit trail is what tells step 4 from step 7, so the record, the trail and the verifier versions are
      // re-read together rather than assumed to have grown. Bumping the token is what makes that happen; nothing
      // here records that the write "worked".
      setReloadToken((token) => token + 1);
    },
    [onGameSelected],
  );

  const adoptVerifier = useCallback((next: VerifierVersionRecord) => {
    setVersions((rows) => {
      const without = rows.filter((row) => row.verifierId !== next.verifierId);
      return [...without, next].sort((left, right) => left.version - right.version);
    });
  }, []);

  const chain = useMemo(() => chains.find((entry) => entry.id === chainId) ?? null, [chainId, chains]);

  const ownsChain = useMemo(() => {
    if (!chain || !walletAddress) return null;
    // An alias owner is not an address: nothing here can compare it, and guessing would be the one mistake that
    // matters — treating a label as an authority.
    if (chain.ownerKind !== "address") return null;
    return chain.owner.toLowerCase() === walletAddress.toLowerCase();
  }, [chain, walletAddress]);

  const ownershipNote = useMemo(() => {
    if (!chain) return "Choose an AppChain in step 2.";
    if (chain.ownerKind !== "address") {
      return "The ledger records an alias for this chain's owner, not an address, so this page cannot compare it with your wallet. Owner actions will still be judged by the service.";
    }
    if (!walletAddress) return "Unlock the wallet to compare its address with the chain's owner.";
    return ownsChain
      ? "The ledger names this wallet as the chain's owner."
      : "The ledger names a different owner. Signed changes will be refused with 403.";
  }, [chain, ownsChain, walletAddress]);

  const value = useMemo<PortalContextValue>(
    () => ({
      walletAddress,
      walletState: sessionState,
      signer,
      session,
      phase,
      sessionError,
      sessionSecondsLeft: session ? sessionRemainingSeconds(session, clock) : 0,
      signIn,
      signOut,
      chains,
      chainsLoading,
      chainsError,
      chainId,
      chain,
      selectChain,
      ownsChain,
      ownershipNote,
      games,
      gameId,
      game,
      selectGame,
      history,
      configured: hasConfiguration(history),
      verifier: latestVerifier(versions),
      versions,
      catalogLoading,
      catalogError,
      catalogUnauthenticated,
      poolGameId,
      poolIdProblem: poolTarget.problem,
      pool,
      poolLoading,
      poolError,
      reloadPool,
      adoptPool,
      reload,
      adoptGame,
      adoptVerifier,
    }),
    [
      adoptGame,
      adoptVerifier,
      catalogError,
      catalogLoading,
      catalogUnauthenticated,
      chain,
      chainId,
      chains,
      chainsError,
      chainsLoading,
      game,
      gameId,
      games,
      history,
      ownsChain,
      ownershipNote,
      pool,
      poolError,
      poolGameId,
      poolLoading,
      poolTarget.problem,
      reloadPool,
      adoptPool,
      phase,
      reload,
      selectChain,
      selectGame,
      session,
      sessionError,
      signIn,
      signOut,
      signer,
      versions,
      walletAddress,
      sessionState,
      clock,
    ],
  );

  return <PortalContext.Provider value={value}>{children}</PortalContext.Provider>;
}

export function usePortal(): PortalContextValue {
  const context = useContext(PortalContext);
  if (!context) throw new Error("usePortal must be used inside PortalProvider.");
  return context;
}
