"use client";

import { useMemo } from "react";
import { Check, LockKeyhole, LogOut, ShieldCheck, TriangleAlert } from "lucide-react";
import { usePortal } from "@/components/games/portal/portal-context";
import { Button, Callout, CopyButton, EmptyState, KeyValue, Panel } from "@/components/games/portal/PortalUi";
import WalletLocked from "@/components/transactions/WalletLocked";
import WalletSetup from "@/components/transactions/WalletSetup";
import { useWalletSession } from "@/components/wallet/WalletSessionProvider";
import { duplicateChainNames, type PortalStepId } from "@/lib/games-portal.types";
import {
  decryptWalletSeed,
  deriveIdentityFromStoredSeed,
  storedPublicKeyToBytes,
  type LocalWalletKeyMaterial,
  type StoredWallet,
} from "@/lib/wallet-crypto";

/**
 * Steps 1 and 2: the key, the session, and the chain.
 *
 * Both are about identity rather than about the game, and both state plainly what they do not do: the session
 * grants no power over a game, and a chain's name grants no ownership of it.
 */

export default function IdentitySteps({ step }: { step: Extract<PortalStepId, "wallet" | "chain"> }) {
  return step === "wallet" ? <WalletStep /> : <ChainStep />;
}

function WalletStep() {
  const portal = usePortal();
  const { storedWallet, unlock, lock } = useWalletSession();

  const handleUnlocked = (material: LocalWalletKeyMaterial) => unlock(material);
  const handleCreated = async (wallet: StoredWallet, password: string) => {
    const seed = await decryptWalletSeed(wallet.encryptedSeed, password);
    try {
      const material = await deriveIdentityFromStoredSeed(
        seed,
        storedPublicKeyToBytes(wallet),
        wallet.address,
        wallet.createdAt,
      );
      unlock(material, wallet);
    } finally {
      seed.fill(0);
    }
  };

  return (
    <div className="space-y-6">
      <Callout tone="info" title="How the key is used">
        The wallet is a Dilithium-5 key pair held only in this browser, encrypted under a password you choose.
        Signing happens here. What travels to UltraNet is a public key and a signature — never a private key, a
        seed or a password — so there is no server-side copy of your key to leak or to use.
      </Callout>

      {portal.walletState === "checking" && (
        <Panel title="Reading the local wallet">
          <p className="text-sm text-platinum/70">Looking for a wallet stored in this browser.</p>
        </Panel>
      )}

      {portal.walletState === "none" && (
        <Panel title="Create or restore the wallet" eyebrow="Step 1">
          <p className="mb-5 max-w-prose text-sm leading-6 text-platinum/70">
            A game is administered by the key that owns its AppChain. If you created a wallet already, restore it
            from its recovery phrase instead of making a second key.
          </p>
          <WalletSetup onCreated={handleCreated} />
        </Panel>
      )}

      {portal.walletState === "locked" && storedWallet && (
        <Panel title="Unlock the wallet" eyebrow="Step 1">
          <p className="mb-5 max-w-prose text-sm leading-6 text-platinum/70">
            The encrypted key is in this browser. Unlock it to sign the sign-in challenge and, later, each change
            to your game.
          </p>
          <WalletLocked wallet={storedWallet} onUnlocked={handleUnlocked} onCreated={handleCreated} />
        </Panel>
      )}

      {portal.walletState === "unlocked" && (
        <>
          <Panel
            title="Connected wallet"
            eyebrow="Step 1"
            actions={
              <span className="flex flex-wrap items-center gap-2">
                {portal.phase === "live" ? (
                  <Button variant="ghost" onClick={() => void portal.signOut()}>
                    <LogOut className="h-3.5 w-3.5" aria-hidden="true" /> Sign out
                  </Button>
                ) : (
                  <Button variant="primary" busy={portal.phase === "signing"} onClick={() => void portal.signIn()}>
                    {portal.phase === "signing" ? "Signing" : "Sign the challenge"}
                  </Button>
                )}
                {/* The lock the Portfolio offers, in the place the session lives: it wipes the key, the session
                    ends with it, and this panel asks for the password again instead of showing a session the page
                    can no longer prove. */}
                <Button variant="ghost" onClick={lock}>
                  <LockKeyhole className="h-3.5 w-3.5" aria-hidden="true" /> Lock wallet
                </Button>
              </span>
            }
          >
            <KeyValue
              items={[
                {
                  label: "Address (the key's hash)",
                  value: <span className="font-mono">{portal.walletAddress ?? "—"}</span>,
                  copy: portal.walletAddress ?? undefined,
                },
                {
                  label: "Session",
                  value:
                    portal.phase === "live"
                      ? `Live · ${Math.max(0, Math.floor(portal.sessionSecondsLeft / 60))} min left`
                      : portal.phase === "expired"
                        ? "Expired"
                        : portal.phase === "signing"
                          ? "Signing"
                          : "Not signed in",
                },
              ]}
            />

            {portal.phase === "live" && (
              <p className="mt-4 flex items-start gap-2 text-sm leading-6 text-platinum/70">
                <ShieldCheck className="mt-0.5 h-4 w-4 shrink-0 text-cyan-glow" aria-hidden="true" />
                <span>
                  The session proves this wallet to the games service for one hour. It does not authorise changes:
                  each one is signed separately and checked against the ledger&apos;s owner of the chain.
                </span>
              </p>
            )}

            {portal.phase === "expired" && (
              <div className="mt-4">
                <Callout tone="warning" title="The session expired">
                  Signing in again re-proves the key. There is no token refresh, because the service grants
                  sessions, not this page.
                </Callout>
              </div>
            )}

            {portal.sessionError && (
              <p role="alert" className="mt-4 border border-amber-300/40 bg-amber-300/[0.08] px-3 py-2 text-sm leading-6 text-platinum/85">
                {portal.sessionError}
              </p>
            )}

            <p className="mt-4 font-mono text-[10px] leading-5 text-platinum-muted">
              A refused signature is reported by the service as &ldquo;the sign-in could not be verified&rdquo; — the
              same answer it gives for an expired, replayed or unknown challenge, so a probe cannot tell them apart.
            </p>
          </Panel>
        </>
      )}
    </div>
  );
}

function shorten(address: string): string {
  return address.length > 20 ? `${address.slice(0, 12)}…${address.slice(-8)}` : address;
}

function ChainStep() {
  const portal = usePortal();

  const duplicates = useMemo(() => duplicateChainNames(portal.chains), [portal.chains]);

  if (portal.chainsError) {
    return (
      <Panel title="The AppChain list could not be read">
        <p role="alert" className="text-sm leading-6 text-platinum/85">{portal.chainsError}</p>
        <p className="mt-3 text-sm leading-6 text-platinum/70">
          This reads the ledger through the node&apos;s AppChain overview. Without it nothing here can be checked
          for ownership, so the flow stops rather than guessing.
        </p>
      </Panel>
    );
  }

  if (portal.chainsLoading) {
    return (
      <Panel title="Reading AppChains">
        <p className="text-sm text-platinum/70">Asking the ledger which chains exist and who owns them.</p>
      </Panel>
    );
  }

  if (portal.chains.length === 0) {
    return (
      <EmptyState title="No AppChains are registered">
        A game is registered against a chain, and this node lists none. Creating one is an L1 action, outside this
        portal.
      </EmptyState>
    );
  }

  return (
    <div className="space-y-6">
      <Callout tone="info" title="Identity is the chain id">
        A chain&apos;s name is a label and is not globally unique — two chains can carry the same one. Everything
        here is keyed by <span className="font-mono">chain_id</span>, and ownership is never inferred from a name.
      </Callout>

      {duplicates.length > 0 && (
        <Callout tone="warning" title="Two or more chains share a name">
          {duplicates.join(", ")} — they are different chains. Check the id and the owner&apos;s address before
          selecting, because a name cannot tell them apart.
        </Callout>
      )}

      <div className="space-y-3">
        {portal.chains.map((chain) => {
          const selected = portal.chainId === chain.id;
          const ownerIsAddress = chain.ownerKind === "address";
          const isOwn = ownerIsAddress && portal.walletAddress !== null && chain.owner.toLowerCase() === portal.walletAddress.toLowerCase();
          return (
            <article
              key={chain.id}
              className={`border p-4 ${selected ? "border-cyan-glow/60 bg-cyan-glow/[0.04]" : "border-platinum/10 bg-ink-black/70"}`}
            >
              <div className="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
                <div className="min-w-0">
                  <h3 className="font-space-grotesk text-base font-bold uppercase tracking-[0.06em] text-platinum">
                    <span className="font-mono text-xs text-cyan-glow">ID_{chain.id}</span> {chain.name}
                  </h3>
                  <p className="mt-2 break-all font-mono text-[11px] text-platinum-muted">
                    owner {ownerIsAddress ? chain.owner : `"${chain.owner}" (an alias, not an address)`}
                  </p>
                  <p className="mt-2 flex flex-wrap items-center gap-2 text-xs leading-5">
                    {isOwn ? (
                      <span className="inline-flex items-center gap-1.5 text-cyan-glow">
                        <Check className="h-3.5 w-3.5" aria-hidden="true" /> This wallet owns it
                      </span>
                    ) : ownerIsAddress ? (
                      <span className="inline-flex items-center gap-1.5 text-amber-300">
                        <TriangleAlert className="h-3.5 w-3.5" aria-hidden="true" /> A different address owns it
                      </span>
                    ) : (
                      <span className="inline-flex items-center gap-1.5 text-platinum-muted">
                        <TriangleAlert className="h-3.5 w-3.5" aria-hidden="true" /> Ownership cannot be compared: the
                        ledger recorded an alias
                      </span>
                    )}
                  </p>
                </div>
                <div className="flex shrink-0 items-center gap-2">
                  {ownerIsAddress && (
                    <CopyButton value={chain.owner} label="Copy owner" />
                  )}
                  <Button
                    variant={selected ? "primary" : "ghost"}
                    onClick={() => portal.selectChain(chain.id)}
                    aria-pressed={selected}
                  >
                    {selected ? "Selected" : "Use this chain"}
                  </Button>
                </div>
              </div>
            </article>
          );
        })}
      </div>

      {portal.chain && (
        <Panel title="Ownership check" eyebrow={`Chain ${portal.chain.id}`}>
          <KeyValue
            items={[
              { label: "Chain id", value: <span className="font-mono">{portal.chain.id}</span> },
              { label: "Name (a label, not an identity)", value: portal.chain.name },
              {
                label: "Owner on the ledger",
                value: <span className="font-mono">{shorten(portal.chain.owner)}</span>,
                copy: portal.chain.ownerKind === "address" ? portal.chain.owner : undefined,
              },
              {
                label: "Connected wallet",
                value: <span className="font-mono">{portal.walletAddress ? shorten(portal.walletAddress) : "—"}</span>,
                copy: portal.walletAddress ?? undefined,
              },
            ]}
          />
          <p
            className={`mt-4 text-sm leading-6 ${portal.ownsChain ? "text-cyan-glow" : "text-platinum/70"}`}
          >
            {portal.ownershipNote}
          </p>
          <p className="mt-3 font-mono text-[10px] leading-5 text-platinum-muted">
            This page does not create a chain and does not transfer one. Ownership changes are L1 actions signed on
            the ledger.
          </p>
        </Panel>
      )}
    </div>
  );
}
