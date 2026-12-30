"use client";

import { useState } from "react";
import { usePortal } from "@/components/games/portal/portal-context";
import {
  Button,
  Callout,
  CopyButton,
  EmptyState,
  Field,
  KeyValue,
  Panel,
  RefusalNotice,
  TextInput,
} from "@/components/games/portal/PortalUi";
import { useSubmit } from "@/components/games/portal/use-submit";
import PolicyStep from "@/components/games/portal/steps/PolicyStep";
import { hashProblem } from "@/lib/games-admin";
import { buildPoolFundingBody, proofTimestampProblem } from "@/lib/games-admin-signing";
import { claimPoolFunding } from "@/lib/games-portal";
import { poolClaimRefusal } from "@/lib/games-portal.types";
import { GAMES_PAYOUT_ADDRESS } from "@/lib/links";

/**
 * Step 12: record the transfer that funds this game's rewards.
 *
 * One signature over one transaction hash, made in this browser after an explicit click. The page sends no
 * transaction, proposes no policy and switches no payout on: it claims a transfer that already happened, and the
 * service checks the ledger before it believes the claim.
 *
 * The id in the path is the game's **runtime** identity, resolved in the portal context, never the listing id the
 * page was opened with: the service keys a pool by the row the reward path uses, and a listing id would answer
 * `no such game` while looking like "this game has no pool".
 */
export default function PoolStep() {
  const portal = usePortal();
  const submit = useSubmit();
  const [txHash, setTxHash] = useState("");
  const [touched, setTouched] = useState(false);

  const game = portal.game;
  const pool = portal.pool;
  const hashIssue = hashProblem(txHash, "The transaction hash");

  if (!game) {
    // Signed out, "this chain has no game" is a statement about the developer's catalog made out of a missing
    // sign-in — and the panel above already says which one it is, so the body says the same thing.
    return portal.session === null || portal.catalogUnauthenticated ? (
      <Callout tone="warning" title="Sign in to see your games">
        The catalog this page edits is the owner&rsquo;s own view, read with the wallet session from step 1. Without
        it, whether this chain has a game — and therefore a pool — is unknown rather than empty.
      </Callout>
    ) : (
      <EmptyState title="No game on this chain yet">
        Register one in step 3. A pool belongs to a game, so there is nothing to fund until the listing exists.
      </EmptyState>
    );
  }

  const claim = () =>
    submit.run(async () => {
      if (!portal.signer) throw new Error("Unlock the browser wallet to sign the claim.");
      if (!portal.poolGameId) throw new Error(portal.poolIdProblem ?? "This game's pool cannot be named from its record.");
      const stampProblem = proofTimestampProblem(Math.floor(Date.now() / 1000));
      if (stampProblem) throw new Error(stampProblem);
      const body = await buildPoolFundingBody(portal.signer, {
        chainId: game.chainId ?? portal.chain!.id,
        gameId: portal.poolGameId,
        txHash,
      });
      // The reply is the pool *after* the deposit — the row the service will keep — so rendering it is rendering
      // the ledger's answer rather than adding the amount to what this page last read.
      const updated = await claimPoolFunding(portal.poolGameId, body);
      portal.adoptPool(updated);
      submit.setDone(
        `Recorded. The service counts ${updated.funded} units in this pool and reports ${updated.available} available. No payout was enabled by this claim.`,
      );
    });

  const sendTo = GAMES_PAYOUT_ADDRESS;

  return (
    <div className="space-y-6">
      {!portal.signer && (
        <Callout tone="warning" title="The wallet is not ready to sign">
          Unlock the browser wallet in step 1. The claim is signed with it; the read above needs no key and works
          either way.
        </Callout>
      )}

      <Panel
        title="Pool"
        eyebrow="As the service reports it"
        actions={
          <Button variant="ghost" busy={portal.poolLoading} onClick={portal.reloadPool}>
            Reload
          </Button>
        }
      >
        {portal.poolError ? (
          <Callout tone="error" title="The pool could not be read">
            {portal.poolError} Nothing here is a zero balance: without a pool row this page cannot say what the game
            holds.
          </Callout>
        ) : !pool ? (
          <p className="font-mono text-[11px] uppercase tracking-[0.14em] text-platinum-muted">
            {portal.poolLoading ? "Reading the pool…" : "No pool has been read."}
          </p>
        ) : (
          <>
            <dl className="grid grid-cols-2 gap-2 sm:grid-cols-3">
              {[
                { label: "Funded", value: pool.funded },
                { label: "Reserved", value: pool.reserved },
                { label: "Paid", value: pool.paid },
                { label: "Withdrawn", value: pool.withdrawn },
                { label: "Fees held", value: pool.feesReserved },
                { label: "Fees paid", value: pool.feesPaid },
              ].map((entry) => (
                <div key={entry.label} className="min-w-0 border border-platinum/10 px-3 py-2">
                  <dt className="font-mono text-[10px] uppercase tracking-[0.14em] text-platinum-muted">
                    {entry.label}
                  </dt>
                  <dd className="mt-1 font-mono text-lg tabular-nums text-platinum">{entry.value}</dd>
                </div>
              ))}
            </dl>

            <div className="mt-2 flex flex-wrap items-baseline justify-between gap-2 border border-cyan-glow/40 bg-cyan-glow/[0.06] px-3 py-2">
              <span className="font-mono text-[10px] uppercase tracking-[0.14em] text-cyan-glow">Available</span>
              <span className="font-mono text-lg tabular-nums text-cyan-glow">{pool.available}</span>
            </div>

            <p className="mt-3 font-mono text-[10px] leading-5 text-platinum-muted">
              Counted in the ledger&rsquo;s base units, as the service reports them. Available is funded − reserved −
              paid − withdrawn − fees held − fees paid: the only money a new reward or a withdrawal may use. The two
              fee columns are the pool&rsquo;s own network costs, never the platform&rsquo;s.
            </p>

            <div className="mt-4">
              <KeyValue
                items={[
                  {
                    label: "Pool id (runtime game)",
                    value: <span className="font-mono">{pool.gameId}</span>,
                    copy: pool.gameId,
                  },
                  {
                    label: "AppChain",
                    value: (
                      <span className="font-mono">#{game.chainId ?? portal.chain?.id ?? "not reported"}</span>
                    ),
                  },
                ]}
              />
            </div>
          </>
        )}
      </Panel>

      <Panel title="Record a deposit" eyebrow="Step 12">
        <KeyValue
          items={[
            {
              label: "Send to",
              value: sendTo ? (
                <span className="font-mono">{sendTo}</span>
              ) : (
                <span className="text-platinum/70">the games service&rsquo;s payout address</span>
              ),
              copy: sendTo ?? undefined,
            },
            {
              label: "From",
              value: <span className="font-mono">{portal.walletAddress ?? "no wallet connected"}</span>,
              copy: portal.walletAddress ?? undefined,
            },
          ]}
        />
        {!sendTo && (
          <p className="mt-3 font-mono text-[10px] leading-5 text-platinum-muted">
            This build was compiled without{" "}
            <span className="text-platinum/80">NEXT_PUBLIC_GAMES_PAYOUT_ADDRESS</span>, so the destination is not
            printed here. The service names it in its own refusal, and the ledger checks both parties before a hash
            is accepted.
          </p>
        )}

        <ul className="mt-4 space-y-1.5 text-sm leading-6 text-platinum/70">
          <li>A confirmed transfer on this game&rsquo;s AppChain. A pending one is refused until it confirms.</li>
          <li>Sent by this wallet, to the payout address above, for a non-zero amount.</li>
          <li>A hash that has not already funded a pool: each transfer counts once.</li>
        </ul>

        <div className="mt-4">
          <Field
            label="L1 transaction hash"
            htmlFor="pool-tx-hash"
            hint="64 lowercase hexadecimal characters. The claim signs this hash, not the transfer."
            error={touched ? hashIssue : null}
          >
            <TextInput
              id="pool-tx-hash"
              value={txHash}
              maxLength={64}
              spellCheck={false}
              autoComplete="off"
              placeholder="64 lowercase hex characters"
              onChange={(event) => {
                setTxHash(event.target.value);
                submit.setError(null);
              }}
              aria-invalid={Boolean(touched && hashIssue)}
            />
          </Field>
        </div>

        <div className="mt-4 flex flex-wrap items-center gap-3">
          <Button
            variant="primary"
            busy={submit.busy}
            disabled={!portal.signer || !pool || !portal.poolGameId}
            onClick={() => {
              setTouched(true);
              if (hashIssue) return;
              void claim();
            }}
          >
            Sign and claim
          </Button>
          <CopyButton value={txHash.trim()} label="Copy the hash" />
        </div>

        {submit.error && (
          <div className="mt-4">
            <RefusalNotice
              message={poolClaimRefusal(submit.error.message, submit.error.code, portal.poolGameId)}
              code={submit.error.code}
            />
          </div>
        )}
        {submit.done && (
          <p
            role="status"
            className="mt-4 border border-cyan-glow/40 bg-cyan-glow/[0.06] px-3 py-2 text-sm leading-6 text-platinum/85"
          >
            {submit.done}
          </p>
        )}
      </Panel>

      <Callout tone="info" title="This records a deposit and nothing else">
        The claim adds a confirmed transfer to this game&rsquo;s pool. It proposes no terms and enables no payout: a
        reward is paid only once the owner proposes a policy <em>and</em> an operator approves it, and neither of
        those is signed here.
      </Callout>

      {/* The other half of this step: funded above, promised below. A policy is filed under the same runtime id. */}
      <PolicyStep />
    </div>
  );
}

// The refusal wording lives in `games-portal.types.ts` as `poolClaimRefusal`, so each branch of it is a unit test
// rather than a sentence nobody can check without a service that says exactly the wrong thing.
