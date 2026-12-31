"use client";

import Link from "next/link";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  ChevronLeft,
  ChevronRight,
  Cpu,
  ExternalLink,
  Search,
  Server,
  ShieldAlert,
  ShieldCheck,
  SlidersHorizontal,
  Store,
  X,
} from "lucide-react";
import GameCard from "@/components/games/GameCard";
import GameCover from "@/components/games/GameCover";
import {
  COLLECTIONS,
  FEATURED_RULE,
  activeFilterCount,
  applyFilters,
  catalogEconomicsSummary,
  emptyFilters,
  fetchGameCatalog,
  featuredGames,
  formatPublishedDate,
  inCollection,
  type GameCollection,
  type GameFilters,
} from "@/lib/games";
import { CATEGORY_FILTERS, emptyGameCatalog, type GameCatalog, type GameSummary } from "@/lib/games.types";

const REFRESH_MS = 60_000;
const SHELF_COUNT = 4;

/** The shelves, in the order a browsing player meets them. Each is one field of the catalog. */
const SHELVES: GameCollection[] = ["recent", "verified", "owner_hosted", "free"];

function shelfMembers(games: GameSummary[], collection: GameCollection, now: number): GameSummary[] {
  return games.filter((game) => inCollection(game, collection, now)).slice(0, SHELF_COUNT);
}

/**
 * What the comparison panel says about verification.
 *
 * A built-in game's runtime is the authority — a native game is judged by this build's engine and never by a
 * verifier row — and the listing's declared scheme is the fallback for a game this deployment does not run.
 */
function previewVerification(game: GameSummary): { ok: boolean; text: string } {
  if (game.runtime) {
    return game.runtime.verified
      ? {
          ok: true,
          text: game.runtime.verification === "native" ? "Verified natively" : "Results verified",
        }
      : {
          ok: false,
          text: game.runtime.verification === "native" ? "Engine identity differs" : "Verifier not approved",
        };
  }
  return { ok: game.resultsVerified, text: game.resultsVerified ? "Results verified" : "Not verified" };
}

function collectionLabel(collection: GameCollection): string {
  return COLLECTIONS.find((entry) => entry.id === collection)?.label ?? "All games";
}

function toggle(
  filters: GameFilters,
  key: "freeToPlay" | "entry" | "rewards" | "verified" | "recent",
): GameFilters {
  return { ...filters, [key]: !filters[key] };
}

export default function GamesCatalog() {
  const [catalog, setCatalog] = useState<GameCatalog>(emptyGameCatalog);
  const [filters, setFilters] = useState<GameFilters>(emptyFilters);
  const [previewId, setPreviewId] = useState<string | null>(null);
  const [panelOpen, setPanelOpen] = useState(false);
  const resultsHeading = useRef<HTMLHeadingElement | null>(null);
  const rail = useRef<HTMLUListElement | null>(null);

  const load = useCallback(async (signal: AbortSignal) => {
    try {
      const { games, economics } = await fetchGameCatalog(signal);
      setCatalog({ status: "live", games, economics, updatedAt: Date.now() });
    } catch {
      if (signal.aborted) return;
      // A failed read shows nothing rather than the previous list: a stale catalog would present a
      // withdrawn game as still on offer.
      setCatalog({ status: "unavailable", games: [], economics: emptyGameCatalog().economics, updatedAt: null });
    }
  }, []);

  useEffect(() => {
    const controller = new AbortController();
    void load(controller.signal);
    const interval = window.setInterval(() => void load(controller.signal), REFRESH_MS);
    return () => {
      controller.abort();
      window.clearInterval(interval);
    };
  }, [load]);

  // One clock reading per catalog snapshot, so every section agrees on what "recently" means.
  const now = useMemo(
    () => (catalog.updatedAt === null ? 0 : Math.floor(catalog.updatedAt / 1000)),
    [catalog.updatedAt],
  );

  const featured = useMemo(() => featuredGames(catalog.games), [catalog.games]);
  const preview = useMemo(
    () => featured.find((game) => game.gameId === previewId) ?? featured[0] ?? null,
    [featured, previewId],
  );
  const visible = useMemo(() => applyFilters(catalog.games, filters, now), [catalog.games, filters, now]);
  const narrowing = activeFilterCount(filters) > 0;
  const shelves = useMemo(
    () =>
      SHELVES.map((id) => ({ id, games: shelfMembers(catalog.games, id, now) })).filter(
        (shelf) => shelf.games.length > 0,
      ),
    [catalog.games, now],
  );

  const setCollection = useCallback((collection: GameCollection) => {
    setFilters((current) => ({ ...current, collection }));
  }, []);

  const clearAll = useCallback(() => {
    setFilters(emptyFilters());
    setPanelOpen(false);
  }, []);

  const applyAndShowResults = useCallback(() => {
    setPanelOpen(false);
    // Move the reader to what changed rather than leaving them on a closed panel.
    resultsHeading.current?.focus();
  }, []);

  const scrollRail = useCallback((direction: -1 | 1) => {
    rail.current?.scrollBy({ left: direction * 320, behavior: "smooth" });
  }, []);

  const previewHref = preview ? `/games/${preview.gameId}` : "/games";

  return (
    <div className="mx-auto w-full max-w-7xl px-4 pb-24 pt-24 sm:px-6 sm:pt-28">
      {/* The store's own bar: what this is, how to narrow it, and the way in for a developer. */}
      <div className="flex flex-col gap-3 border-b border-platinum/10 pb-4 lg:flex-row lg:items-center lg:justify-between">
        <div className="flex flex-wrap items-baseline gap-x-4 gap-y-1">
          <h1 className="font-space-grotesk text-2xl font-bold uppercase tracking-tight text-platinum sm:text-3xl">
            Games
          </h1>
          <p className="font-mono text-[10px] uppercase tracking-[0.16em] text-platinum-muted">
            {catalog.status === "live"
              ? `${catalog.games.length} published${narrowing ? ` · ${visible.length} matching` : ""}`
              : catalog.status === "loading"
                ? "reading catalog"
                : "catalog unavailable"}
          </p>
        </div>

        <div className="flex w-full flex-col gap-2 sm:w-auto sm:flex-row sm:items-center">
          <div className="relative w-full sm:w-72">
            <label htmlFor="games-search" className="sr-only">
              Search games by name or description
            </label>
            <Search
              className="pointer-events-none absolute left-3 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-platinum-muted"
              aria-hidden="true"
            />
            <input
              id="games-search"
              type="search"
              value={filters.search}
              onChange={(event) => setFilters((current) => ({ ...current, search: event.target.value }))}
              placeholder="Search games"
              className="w-full border border-platinum/15 bg-ink-black py-2 pl-9 pr-3 font-mono text-xs text-platinum placeholder:text-platinum-muted focus:border-cyan-glow focus:outline-none focus-visible:ring-1 focus-visible:ring-cyan-glow"
            />
          </div>
          <div className="flex gap-2">
            <button
              type="button"
              onClick={() => setPanelOpen((open) => !open)}
              aria-expanded={panelOpen}
              aria-controls="games-filters"
              className={`flex flex-1 items-center justify-center gap-2 border px-3 py-2 font-mono text-[10px] uppercase tracking-[0.14em] transition-colors focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-cyan-glow sm:flex-none ${
                narrowing
                  ? "border-cyan-glow bg-cyan-glow/10 text-cyan-glow"
                  : "border-platinum/15 text-platinum-muted hover:border-platinum/40 hover:text-platinum"
              }`}
            >
              <SlidersHorizontal className="h-3.5 w-3.5" aria-hidden="true" />
              Filters
              {narrowing ? <span className="tabular-nums">{activeFilterCount(filters)}</span> : null}
            </button>
            <Link
              href="/games/developers"
              className="flex flex-1 items-center justify-center border border-platinum/15 px-3 py-2 font-mono text-[10px] uppercase tracking-[0.14em] text-platinum-muted transition-colors hover:border-platinum/40 hover:text-platinum focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-cyan-glow sm:flex-none"
            >
              For developers
            </Link>
          </div>
        </div>
      </div>

      {/* Collections are fields, not rankings. */}
      {catalog.status === "live" && catalog.games.length > 0 ? (
        <nav aria-label="Game collections" className="mt-4 flex flex-wrap gap-2">
          {COLLECTIONS.map((collection) => (
            <button
              key={collection.id}
              type="button"
              onClick={() => setCollection(collection.id)}
              aria-pressed={filters.collection === collection.id}
              className={`border px-3 py-1.5 font-mono text-[10px] uppercase tracking-[0.14em] transition-colors ${
                filters.collection === collection.id
                  ? "border-cyan-glow bg-cyan-glow text-ink-black"
                  : "border-platinum/15 text-platinum-muted hover:border-platinum/40 hover:text-platinum"
              }`}
            >
              {collection.label}
            </button>
          ))}
        </nav>
      ) : null}

      {/* Genre is the fastest way through a store, so it gets its own row rather than only living in the panel. */}
      {catalog.status === "live" && catalog.games.length > 0 ? (
        <nav aria-label="Game genres" className="mt-3 flex flex-wrap gap-1.5">
          {[{ id: "all", label: "All genres" }, ...CATEGORY_FILTERS].map((genre) => (
            <button
              key={genre.id}
              type="button"
              onClick={() => setFilters((current) => ({ ...current, category: genre.id }))}
              aria-pressed={filters.category === genre.id}
              className={`shrink-0 border px-2.5 py-1 font-mono text-[10px] uppercase tracking-[0.12em] transition-colors ${
                filters.category === genre.id
                  ? "border-platinum/60 text-platinum"
                  : "border-transparent text-platinum-muted hover:text-platinum"
              }`}
            >
              {genre.label}
            </button>
          ))}
        </nav>
      ) : null}

      {panelOpen ? (
        <div
          id="games-filters"
          className="mt-4 max-h-[75vh] overflow-y-auto border border-platinum/15 bg-ink-black p-4 sm:max-h-none sm:overflow-visible sm:p-5"
        >
          <div className="grid gap-5 md:grid-cols-[minmax(0,1.4fr)_minmax(0,1fr)]">
            <fieldset>
              <legend className="font-mono text-[10px] uppercase tracking-[0.16em] text-platinum-muted">Genre</legend>
              <div className="mt-2 flex flex-wrap gap-1.5">
                <button
                  type="button"
                  onClick={() => setFilters((current) => ({ ...current, category: "all" }))}
                  aria-pressed={filters.category === "all"}
                  className={`border px-2.5 py-1 font-mono text-[10px] uppercase tracking-[0.12em] ${
                    filters.category === "all"
                      ? "border-cyan-glow bg-cyan-glow/10 text-cyan-glow"
                      : "border-platinum/15 text-platinum-muted hover:border-platinum/40 hover:text-platinum"
                  }`}
                >
                  All
                </button>
                {CATEGORY_FILTERS.map((entry) => (
                  <button
                    key={entry.id}
                    type="button"
                    onClick={() => setFilters((current) => ({ ...current, category: entry.id }))}
                    aria-pressed={filters.category === entry.id}
                    className={`border px-2.5 py-1 font-mono text-[10px] uppercase tracking-[0.12em] ${
                      filters.category === entry.id
                        ? "border-cyan-glow bg-cyan-glow/10 text-cyan-glow"
                        : "border-platinum/15 text-platinum-muted hover:border-platinum/40 hover:text-platinum"
                    }`}
                  >
                    {entry.label}
                  </button>
                ))}
              </div>
            </fieldset>

            <fieldset>
              <legend className="font-mono text-[10px] uppercase tracking-[0.16em] text-platinum-muted">Hosting</legend>
              <div className="mt-2 flex flex-wrap gap-1.5">
                {(
                  [
                    ["any", "Any"],
                    ["ultranet_hosted", "UltraNet-hosted"],
                    ["owner_hosted", "Owner-hosted"],
                  ] as const
                ).map(([value, label]) => (
                  <button
                    key={value}
                    type="button"
                    onClick={() => setFilters((current) => ({ ...current, hosting: value }))}
                    aria-pressed={filters.hosting === value}
                    className={`border px-2.5 py-1 font-mono text-[10px] uppercase tracking-[0.12em] ${
                      filters.hosting === value
                        ? "border-cyan-glow bg-cyan-glow/10 text-cyan-glow"
                        : "border-platinum/15 text-platinum-muted hover:border-platinum/40 hover:text-platinum"
                    }`}
                  >
                    {label}
                  </button>
                ))}
              </div>
            </fieldset>
          </div>

          <div className="mt-5 grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
            {(
              [
                ["freeToPlay", "Free to play", "declares no ULTRA entry and no reward"],
                ["entry", "ULTRA entry", "declares an entry payment"],
                ["rewards", "ULTRA rewards", "declares a reward for a win"],
                ["verified", "Verified results", "judged by an approved module"],
                ["recent", "Recently published", "published in the last 30 days"],
              ] as const
            ).map(([key, label, hint]) => (
              <label
                key={key}
                className="flex cursor-pointer items-start gap-2.5 border border-platinum/10 px-3 py-2 transition-colors hover:border-platinum/30"
              >
                <input
                  type="checkbox"
                  checked={filters[key]}
                  onChange={() => setFilters((current) => toggle(current, key))}
                  className="mt-0.5 h-3.5 w-3.5 shrink-0 accent-cyan-glow focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-cyan-glow"
                />
                <span className="min-w-0">
                  <span className="block font-mono text-[11px] uppercase tracking-[0.1em] text-platinum">{label}</span>
                  <span className="mt-0.5 block text-xs leading-5 text-platinum-muted">{hint}</span>
                </span>
              </label>
            ))}
          </div>

          <div className="mt-5 flex flex-wrap items-center gap-3 border-t border-platinum/10 pt-4">
            <button
              type="button"
              onClick={applyAndShowResults}
              className="border border-cyan-glow bg-cyan-glow px-4 py-2 font-mono text-[10px] uppercase tracking-[0.14em] text-ink-black"
            >
              Show {visible.length} result{visible.length === 1 ? "" : "s"}
            </button>
            <button
              type="button"
              onClick={clearAll}
              className="font-mono text-[10px] uppercase tracking-[0.14em] text-platinum-muted hover:text-platinum"
            >
              Clear all
            </button>
            <p className="font-mono text-[10px] uppercase tracking-[0.12em] text-platinum-muted">
              {catalogEconomicsSummary(catalog.economics)}
            </p>
          </div>
        </div>
      ) : null}

      {catalog.status === "unavailable" ? (
        <div role="alert" className="mt-8 border border-amber-400/30 bg-amber-400/[0.06] px-5 py-6">
          <p className="flex items-center gap-2 font-mono text-xs uppercase tracking-[0.14em] text-amber-300">
            <AlertTriangle className="h-4 w-4" aria-hidden="true" /> Catalog unavailable
          </p>
          <p className="mt-3 max-w-2xl text-sm leading-6 text-platinum/70">
            The games service did not answer, so nothing is listed. This page does not fall back to a cached
            copy, because a game withdrawn a minute ago would still look playable.
          </p>
          <button
            type="button"
            onClick={() => {
              setCatalog(emptyGameCatalog());
              const controller = new AbortController();
              void load(controller.signal);
            }}
            className="mt-4 border border-platinum/25 px-4 py-2 font-mono text-[10px] uppercase tracking-[0.14em] text-platinum hover:border-cyan-glow hover:text-cyan-glow"
          >
            Try again
          </button>
        </div>
      ) : null}

      {catalog.status === "loading" ? (
        <div aria-busy="true" aria-live="polite" className="mt-6">
          <p className="sr-only">Loading the game catalog.</p>
          <div className="grid gap-4 lg:grid-cols-[minmax(0,1fr)_minmax(0,26rem)]">
            <div className="aspect-[16/9] animate-pulse border border-platinum/10 bg-platinum/[0.03]" />
            <div className="hidden animate-pulse border border-platinum/10 bg-platinum/[0.02] lg:block" />
          </div>
          <div className="mt-8 grid gap-3 [grid-template-columns:repeat(auto-fill,minmax(15rem,1fr))]">
            {[0, 1, 2, 3].map((key) => (
              <div key={key} className="aspect-[4/3] animate-pulse border border-platinum/10 bg-platinum/[0.03]" />
            ))}
          </div>
        </div>
      ) : null}

      {catalog.status === "live" && catalog.games.length === 0 ? (
        <div className="mt-8 border border-dashed border-platinum/20 px-6 py-16 text-center" role="status">
          <Store className="mx-auto h-8 w-8 text-platinum-muted" aria-hidden="true" />
          <h2 className="mt-4 font-space-grotesk text-xl font-bold uppercase tracking-[0.1em] text-platinum">
            No games are published yet
          </h2>
          <p className="mx-auto mt-3 max-w-lg text-sm leading-6 text-platinum/70">
            The catalog is connected and answering — it is simply empty. A game appears here only after its
            owner has registered it against their AppChain and published it.
          </p>
          <Link
            href="/games/developers"
            className="mt-6 inline-flex items-center gap-2 border border-cyan-glow px-5 py-2.5 font-mono text-[11px] uppercase tracking-[0.16em] text-cyan-glow transition-colors hover:bg-cyan-glow hover:text-ink-black"
          >
            Read the developer contract
          </Link>
        </div>
      ) : null}

      {/* The hero: the one game the store leads with, drawn from the stated selection rule. */}
      {catalog.status === "live" && preview && !narrowing ? (
        <section aria-labelledby="store-featured" className="mt-6">
          <h2 id="store-featured" className="sr-only">
            Featured game
          </h2>
          <div className="grid border border-platinum/10 lg:grid-cols-[minmax(0,1fr)_minmax(0,27rem)]">
            <GameCover
              game={preview}
              size="hero"
              className="aspect-[16/9] w-full lg:aspect-auto lg:h-full lg:min-h-[22rem]"
            />
            <div className="flex flex-col gap-4 bg-ink-black p-5 sm:p-6">
              <div className="flex flex-wrap items-center gap-x-3 gap-y-1 font-mono text-[10px] uppercase tracking-[0.16em]">
                <span className="text-cyan-glow">{preview.categoryLabel}</span>
                {preview.chainId !== null ? (
                  <span className="text-platinum-muted">AppChain #{preview.chainId}</span>
                ) : null}
              </div>
              <h3 className="font-space-grotesk text-3xl font-bold uppercase leading-none tracking-tight text-platinum sm:text-4xl">
                {preview.name}
              </h3>
              {preview.description ? (
                <p className="line-clamp-3 text-sm leading-6 text-platinum/70">{preview.description}</p>
              ) : (
                <p className="text-sm leading-6 text-platinum/50">No description yet.</p>
              )}
              <dl className="grid grid-cols-2 gap-x-4 gap-y-2 border-t border-platinum/10 pt-4 font-mono text-[11px]">
                <div>
                  <dt className="sr-only">Hosting</dt>
                  <dd className="flex items-center gap-2 text-platinum/75">
                    {preview.hosting === "owner_hosted" ? (
                      <Server className="h-3.5 w-3.5 shrink-0 text-cyan-glow/60" aria-hidden="true" />
                    ) : (
                      <Cpu className="h-3.5 w-3.5 shrink-0 text-cyan-glow/60" aria-hidden="true" />
                    )}
                    <span className="truncate">{preview.hostingLabel}</span>
                  </dd>
                </div>
                <div>
                  <dt className="sr-only">Verification</dt>
                  <dd className="flex items-center gap-2 text-platinum/75">
                    {previewVerification(preview).ok ? (
                      <ShieldCheck className="h-3.5 w-3.5 shrink-0 text-cyan-glow/70" aria-hidden="true" />
                    ) : (
                      <ShieldAlert className="h-3.5 w-3.5 shrink-0 text-platinum-muted" aria-hidden="true" />
                    )}
                    <span className="truncate">{previewVerification(preview).text}</span>
                  </dd>
                </div>
                <div className="col-span-2">
                  <dt className="sr-only">ULTRA utility</dt>
                  <dd className="flex items-center justify-between gap-3 text-platinum/75">
                    <span className="truncate">{preview.tokenLabel}</span>
                    <span className="shrink-0 text-platinum-muted">{formatPublishedDate(preview.publishedAt)}</span>
                  </dd>
                </div>
              </dl>
              <div className="mt-1 flex flex-wrap items-center gap-3">
                <Link
                  href={previewHref}
                  className="inline-flex items-center gap-2 border border-cyan-glow bg-cyan-glow px-5 py-2.5 font-mono text-[11px] uppercase tracking-[0.16em] text-ink-black transition-opacity hover:opacity-90"
                >
                  View game
                  <ExternalLink className="h-3.5 w-3.5" aria-hidden="true" />
                </Link>
                <details>
                  <summary className="cursor-pointer list-none font-mono text-[10px] uppercase tracking-[0.12em] text-platinum-muted underline decoration-dotted underline-offset-4 hover:text-platinum">
                    How these are chosen
                  </summary>
                  <p className="mt-2 max-w-sm text-xs leading-5 text-platinum-muted">{FEATURED_RULE}</p>
                </details>
              </div>
            </div>
          </div>
        </section>
      ) : null}

      {/* The rail: the same selection as a strip. Selecting one changes the hero above. */}
      {catalog.status === "live" && featured.length > 1 && !narrowing ? (
        <section aria-labelledby="store-rail" className="mt-8">
          <div className="flex items-center justify-between gap-3">
            <h2 id="store-rail" className="font-mono text-[10px] uppercase tracking-[0.18em] text-platinum-muted">
              Featured
            </h2>
            <div className="flex items-center gap-1">
              <button
                type="button"
                onClick={() => scrollRail(-1)}
                aria-label="Scroll featured games left"
                className="border border-platinum/15 p-1.5 text-platinum-muted hover:border-platinum/40 hover:text-platinum"
              >
                <ChevronLeft className="h-3.5 w-3.5" aria-hidden="true" />
              </button>
              <button
                type="button"
                onClick={() => scrollRail(1)}
                aria-label="Scroll featured games right"
                className="border border-platinum/15 p-1.5 text-platinum-muted hover:border-platinum/40 hover:text-platinum"
              >
                <ChevronRight className="h-3.5 w-3.5" aria-hidden="true" />
              </button>
            </div>
          </div>
          <ul
            ref={rail}
            aria-label="Featured games"
            className="mt-3 flex snap-x snap-mandatory gap-3 overflow-x-auto pb-2 [scrollbar-color:rgba(242,243,244,0.25)_transparent] [scrollbar-width:thin] [&::-webkit-scrollbar]:h-1 [&::-webkit-scrollbar-thumb]:bg-platinum/25 [&::-webkit-scrollbar-track]:bg-transparent"
          >
            {featured.map((game) => {
              const selected = preview?.gameId === game.gameId;
              return (
                <li key={game.gameId} className="w-[15.5rem] shrink-0 snap-start">
                  <button
                    type="button"
                    onClick={() => setPreviewId(game.gameId)}
                    aria-pressed={selected}
                    className={`block w-full border text-left transition-colors ${
                      selected
                        ? "border-cyan-glow bg-cyan-glow/[0.07]"
                        : "border-platinum/10 bg-ink-black hover:border-platinum/30"
                    }`}
                  >
                    <GameCover game={game} size="thumb" className="aspect-[16/9] w-full" />
                    <span className="block px-3 py-2.5">
                      <span className="block truncate font-space-grotesk text-sm font-bold text-platinum">
                        {game.name}
                      </span>
                      <span className="mt-0.5 block truncate font-mono text-[10px] uppercase tracking-[0.12em] text-platinum-muted">
                        {game.categoryLabel}
                        {game.chainId !== null ? ` · AppChain #${game.chainId}` : ""}
                      </span>
                    </span>
                  </button>
                </li>
              );
            })}
          </ul>
        </section>
      ) : null}

      {/* Shelves: one field each, shown only while browsing. */}
      {catalog.status === "live" && !narrowing
        ? shelves.map((shelf) => (
            <section key={shelf.id} aria-labelledby={`shelf-${shelf.id}`} className="mt-10">
              <div className="flex items-baseline justify-between gap-3 border-b border-platinum/10 pb-2">
                <h2
                  id={`shelf-${shelf.id}`}
                  className="font-space-grotesk text-lg font-bold uppercase tracking-[0.12em] text-platinum"
                >
                  {collectionLabel(shelf.id)}
                </h2>
                <button
                  type="button"
                  onClick={() => setCollection(shelf.id)}
                  className="font-mono text-[10px] uppercase tracking-[0.14em] text-cyan-glow/80 hover:text-cyan-glow"
                >
                  See all
                </button>
              </div>
              <div className="mt-4 grid gap-3 [grid-template-columns:repeat(auto-fill,minmax(15rem,1fr))]">
                {shelf.games.map((game) => (
                  <GameCard key={game.gameId} game={game} variant="shelf" />
                ))}
              </div>
            </section>
          ))
        : null}

      {catalog.status === "live" && catalog.games.length > 0 ? (
        <section aria-labelledby="games-results" className="mt-12">
          <div className="flex flex-wrap items-end justify-between gap-3 border-b border-platinum/10 pb-2">
            <h2
              id="games-results"
              ref={resultsHeading}
              tabIndex={-1}
              className="font-space-grotesk text-lg font-bold uppercase tracking-[0.12em] text-platinum focus:outline-none"
            >
              {narrowing ? "Matching games" : "All games"}
            </h2>
            <p className="font-mono text-[10px] uppercase tracking-[0.14em] text-platinum-muted" aria-live="polite">
              {visible.length} of {catalog.games.length}
            </p>
          </div>

          {narrowing ? (
            <div className="mt-3 flex flex-wrap items-center gap-2">
              {filters.collection !== "all" ? (
                <Chip label={collectionLabel(filters.collection)} onClear={() => setCollection("all")} />
              ) : null}
              {filters.category !== "all" ? (
                <Chip
                  label={CATEGORY_FILTERS.find((entry) => entry.id === filters.category)?.label ?? filters.category}
                  onClear={() => setFilters((current) => ({ ...current, category: "all" }))}
                />
              ) : null}
              {filters.hosting !== "any" ? (
                <Chip
                  label={filters.hosting === "owner_hosted" ? "Owner-hosted" : "UltraNet-hosted"}
                  onClear={() => setFilters((current) => ({ ...current, hosting: "any" }))}
                />
              ) : null}
              {filters.freeToPlay ? (
                <Chip label="Free to play" onClear={() => setFilters((current) => toggle(current, "freeToPlay"))} />
              ) : null}
              {filters.entry ? (
                <Chip label="ULTRA entry" onClear={() => setFilters((current) => toggle(current, "entry"))} />
              ) : null}
              {filters.rewards ? (
                <Chip label="ULTRA rewards" onClear={() => setFilters((current) => toggle(current, "rewards"))} />
              ) : null}
              {filters.verified ? (
                <Chip label="Verified results" onClear={() => setFilters((current) => toggle(current, "verified"))} />
              ) : null}
              {filters.recent ? (
                <Chip label="Recently published" onClear={() => setFilters((current) => toggle(current, "recent"))} />
              ) : null}
              {filters.search.trim() ? (
                <Chip
                  label={`“${filters.search.trim()}”`}
                  onClear={() => setFilters((current) => ({ ...current, search: "" }))}
                />
              ) : null}
              <button
                type="button"
                onClick={clearAll}
                className="ml-1 font-mono text-[10px] uppercase tracking-[0.12em] text-platinum-muted underline decoration-dotted underline-offset-4 hover:text-platinum"
              >
                Clear all
              </button>
            </div>
          ) : null}

          {visible.length === 0 ? (
            <div role="status" className="mt-5 border border-dashed border-platinum/20 px-6 py-12 text-center">
              <p className="font-mono text-xs uppercase tracking-[0.16em] text-platinum">No game matches those filters</p>
              <p className="mx-auto mt-2 max-w-md text-sm leading-6 text-platinum/60">
                {catalog.games.length} game{catalog.games.length === 1 ? " is" : "s are"} published. Try a
                different name, or clear the filters.
              </p>
              <button
                type="button"
                onClick={clearAll}
                className="mt-5 border border-platinum/20 px-4 py-2 font-mono text-[10px] uppercase tracking-[0.14em] text-platinum/80 hover:border-cyan-glow hover:text-cyan-glow"
              >
                Show every published game
              </button>
            </div>
          ) : (
            <div className="mt-5 grid gap-3 [grid-template-columns:repeat(auto-fill,minmax(16rem,1fr))]">
              {visible.map((game) => (
                <GameCard key={game.gameId} game={game} />
              ))}
            </div>
          )}
        </section>
      ) : null}
    </div>
  );
}

function Chip({ label, onClear }: { label: string; onClear: () => void }) {
  return (
    <button
      type="button"
      onClick={onClear}
      className="flex items-center gap-1.5 border border-cyan-glow/40 bg-cyan-glow/[0.08] px-2 py-1 font-mono text-[10px] uppercase tracking-[0.1em] text-cyan-glow hover:bg-cyan-glow/20"
    >
      <span>{label}</span>
      <X className="h-3 w-3" aria-hidden="true" />
      <span className="sr-only">Remove this filter</span>
    </button>
  );
}
