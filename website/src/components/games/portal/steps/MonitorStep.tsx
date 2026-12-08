"use client";

import { useEffect, useState } from "react";
import { RefreshCw } from "lucide-react";
import { usePortal } from "@/components/games/portal/portal-context";
import { Button, Callout, EmptyState, KeyValue, Panel } from "@/components/games/portal/PortalUi";
import { fetchGame, GamesRequestError, endpointStatusLabel, hostingLabel } from "@/lib/games";
import { publicationLabel } from "@/lib/games-portal.types";

/**
 * Step 12: the game's actual state.
 *
 * Every value here is a field the service returned, and each one is labelled with what it does and does not
 * establish. In particular the catalog records registration, publication and endpoint observations — it makes no
 * claim of finality about anything, and this page adds none: there is no "confirmed" badge here because there is
 * nothing in the API that would earn one.
 */

type PublicListing = { state: "loading" } | { state: "listed" } | { state: "unlisted" } | { state: "unknown"; message: string };

function readTimestamp(value: number | null): string {
  return value ? new Date(value * 1000).toISOString() : "—";
}

export default function MonitorStep() {
  const portal = usePortal();
  const game = portal.game;
  const [listing, setListing] = useState<PublicListing>({ state: "loading" });
  const [refreshing, setRefreshing] = useState(false);
  // A re-read must re-read *everything* on this step, including the public route; otherwise the button retries
  // half the page and leaves the rest showing a moment that has passed.
  const [reloadCount, setReloadCount] = useState(0);

  useEffect(() => {
    if (!game) {
      setListing({ state: "loading" });
      return;
    }
    const controller = new AbortController();
    setListing({ state: "loading" });
    fetchGame(game.gameId, controller.signal)
      .then(() => {
        if (!controller.signal.aborted) setListing({ state: "listed" });
      })
      .catch((error) => {
        if (controller.signal.aborted) return;
        // A 404 from the public route is a fact: the game is not offered. Anything else is a read that failed,
        // and saying "unpublished" after a network error would be inventing a publication state.
        if (error instanceof GamesRequestError && error.status === 404) {
          setListing({ state: "unlisted" });
          return;
        }
        setListing({
          state: "unknown",
          message: error instanceof Error ? error.message : "The public listing could not be read.",
        });
      });
    return () => controller.abort();
  }, [game, reloadCount]);

  const refresh = async () => {
    setRefreshing(true);
    try {
      await portal.reload();
      setReloadCount((count) => count + 1);
    } finally {
      setRefreshing(false);
    }
  };

  if (!game) {
    // A failed read is not an absence. Saying "no game to monitor" here would tell a developer to register a
    // game they may already have — which is exactly what the browser rehearsal caught. A missing session is the
    // same mistake in a different coat: the owner's catalog cannot be read without one, so its silence proves
    // nothing about whether a game exists.
    const cannotTell =
      portal.catalogError ??
      (portal.catalogUnauthenticated
        ? "The owner's catalog is read with the wallet session from step 1, and there is no live one. Sign in and it will be read."
        : null);
    return cannotTell ? (
      <div className="space-y-6">
        <div role="alert" className="border border-amber-300/40 bg-amber-300/[0.08] px-4 py-3">
          <p className="font-mono text-[10px] uppercase tracking-[0.16em] text-amber-300">The catalog could not be read</p>
          <p className="mt-1 text-sm leading-6 text-platinum/85">
            {cannotTell} Whether a game exists here is unknown until the service answers; nothing has been changed
            by the failure.
          </p>
        </div>
        <Button variant="ghost" busy={refreshing} onClick={() => void refresh()}>
          <RefreshCw className="h-3.5 w-3.5" aria-hidden="true" /> Re-read
        </Button>
      </div>
    ) : (
      <EmptyState title="No game to monitor">
        Register a game in step 3 and its state will appear here, read from the catalog rather than remembered.
      </EmptyState>
    );
  }

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <p className="font-mono text-[10px] uppercase tracking-[0.14em] text-platinum-muted">
          Read from the catalog, the audit trail and the public route
        </p>
        <Button variant="ghost" busy={refreshing} onClick={() => void refresh()}>
          <RefreshCw className="h-3.5 w-3.5" aria-hidden="true" /> Re-read
        </Button>
      </div>

      {portal.catalogError && (
        <div role="alert" className="border border-amber-300/40 bg-amber-300/[0.08] px-4 py-3">
          <p className="font-mono text-[10px] uppercase tracking-[0.16em] text-amber-300">Could not re-read the catalog</p>
          <p className="mt-1 text-sm leading-6 text-platinum/85">
            {portal.catalogError} What is shown below is the last successful read and may be out of date. Nothing
            has been changed by the failure.
          </p>
        </div>
      )}

      <Panel title="Game state" eyebrow="Step 12">
        <KeyValue
          items={[
            { label: "Game id", value: <span className="font-mono">{game.gameId}</span>, copy: game.gameId },
            { label: "Name", value: game.name || "—" },
            { label: "Chain id", value: <span className="font-mono">{game.chainId ?? "not reported"}</span> },
            { label: "Publication", value: publicationLabel(game) },
            { label: "Operation status", value: game.status === "unknown" ? "not reported" : game.status },
            { label: "Hosting", value: hostingLabel(game.hostingModel) },
            { label: "Genre", value: game.category },
            { label: "ULTRA model (declared)", value: game.tokenModel === "unknown" ? "not reported" : game.tokenModel },
            { label: "Validation scheme", value: game.validationScheme === "unknown" ? "not reported" : game.validationScheme },
            { label: "Approved verifier", value: game.adapterRef ?? "none linked" },
            { label: "Updated", value: readTimestamp(game.updatedAt || null) },
          ]}
        />
        <p className="mt-4 font-mono text-[10px] leading-5 text-platinum-muted">
          The ULTRA line is the declaration on the record. Whether a payment or a payout is enabled is the
          deployment&apos;s decision and is not exposed by this route, so this page does not claim it either way.
        </p>
      </Panel>

      <Panel title="Endpoint" eyebrow="What was last observed">
        {game.hostingModel === "ultranet_hosted" ? (
          <p className="text-sm leading-6 text-platinum/70">
            UltraNet-hosted: there is no owner endpoint to observe. This deployment has no hosted runtime either,
            so nothing is claimed about availability beyond the listing itself.
          </p>
        ) : (
          <>
            <KeyValue
              items={[
                { label: "Registered endpoint", value: <span className="font-mono">{game.endpoint ?? "none"}</span>, copy: game.endpoint ?? undefined },
                { label: "Last observation", value: endpointStatusLabel(game.endpointStatus) },
                { label: "Observed at", value: readTimestamp(game.endpointCheckedAt) },
                { label: "Observed by", value: game.endpointSource ?? "nothing has reported" },
              ]}
            />
            {game.endpointDetail && (
              <p className="mt-3 text-sm leading-6 text-platinum/70">{game.endpointDetail}</p>
            )}
            <p className="mt-3 font-mono text-[10px] leading-5 text-platinum-muted">
              An observation is a fact about one request at one moment, not a health guarantee.
            </p>
          </>
        )}
      </Panel>

      <Panel title="Public listing" eyebrow="The route a player's page reads">
        {listing.state === "loading" && <p className="text-sm text-platinum/70">Reading the public route.</p>}
        {listing.state === "listed" && (
          <p className="text-sm leading-6 text-cyan-glow">
            Offered: the public route answers for this game, so a storefront can list it right now.
          </p>
        )}
        {listing.state === "unlisted" && (
          <p className="text-sm leading-6 text-platinum/70">
            Not offered: the public route answers 404. That is what publication controls — the record stays, and
            this page still shows it.
          </p>
        )}
        {listing.state === "unknown" && (
          <p role="alert" className="text-sm leading-6 text-amber-200">
            The public route could not be read: {listing.message}. Nothing is claimed about the listing until it
            answers.
          </p>
        )}
      </Panel>

      <Panel title="Audit trail" eyebrow={`${portal.history.length} recorded actions`}>
        {portal.history.length === 0 ? (
          <EmptyState title="No owner actions recorded">
            Registration, configuration, publication and status changes are each recorded here with the address
            that signed and the chain owner at the time.
          </EmptyState>
        ) : (
          <div className="overflow-x-auto border border-platinum/10">
            <table className="w-full min-w-[40rem] border-collapse text-left">
              <caption className="sr-only">Every accepted owner action on this game, newest last.</caption>
              <thead>
                <tr className="border-b border-platinum/10 bg-platinum/[0.02]">
                  {["#", "Action", "Signed by", "Chain owner then", "When", "Detail"].map((heading) => (
                    <th
                      key={heading}
                      scope="col"
                      className="px-3 py-2 font-mono text-[10px] uppercase tracking-[0.14em] text-platinum-muted"
                    >
                      {heading}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {portal.history.map((entry) => (
                  <tr key={entry.seq} className="border-b border-platinum/10 last:border-0">
                    <td className="px-3 py-2 align-top font-mono text-[10px] text-platinum-muted">{entry.seq}</td>
                    <th scope="row" className="px-3 py-2 align-top font-mono text-[11px] font-normal text-platinum">
                      {entry.action}
                    </th>
                    <td className="max-w-[10rem] break-all px-3 py-2 align-top font-mono text-[10px] text-platinum/70">
                      {entry.actor}
                    </td>
                    <td className="max-w-[10rem] break-all px-3 py-2 align-top font-mono text-[10px] text-platinum/70">
                      {entry.chainOwner}
                    </td>
                    <td className="px-3 py-2 align-top font-mono text-[10px] text-platinum/70">{readTimestamp(entry.at)}</td>
                    <td className="max-w-[16rem] break-words px-3 py-2 align-top font-mono text-[10px] text-platinum-muted">
                      {entry.detail || "—"}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
        <p className="mt-3 text-sm leading-6 text-platinum/70">
          An entry here means the service accepted a signed change and wrote it in the same transaction as the
          audit row. It is not a statement that a player has seen the game, that a server is healthy, or that
          anything has been anchored.
        </p>
      </Panel>

      <Callout tone="info" title="Accepted is not confirmed">
        Nothing on this page reports an operation as confirmed or finalised, because the catalog establishes
        neither. Registration and publication are facts about the record; an endpoint observation is a fact about
        one probe; and anchoring is a separate L1 action that step 10 reports without claiming finality for.
      </Callout>
    </div>
  );
}
