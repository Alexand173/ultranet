"use client";

import { useState } from "react";
import { Circle, CircleDot, Link2 } from "lucide-react";
import { usePortal } from "@/components/games/portal/portal-context";
import {
  Button,
  Callout,
  EmptyState,
  Field,
  KeyValue,
  Panel,
  RefusalNotice,
  Select,
  TextArea,
  TextInput,
} from "@/components/games/portal/PortalUi";
import {
  GAME_CATEGORIES,
  TOKEN_MODELS,
  categoryProblem,
  descriptionProblem,
  endpointProblem,
  nameProblem,
  tokenModelProblem,
  type TokenModel,
} from "@/lib/games-admin";
import {
  buildChessIdentityBody,
  buildConfigureDeploymentBody,
  buildPublishGameBody,
  buildRegisterGameBody,
  buildUpdateGameBody,
  proofTimestampProblem,
} from "@/lib/games-admin-signing";
import { useSubmit } from "@/components/games/portal/use-submit";
import {
  configureDeployment,
  linkChessIdentity,
  registerGame,
  setPublished,
  updateGame,
} from "@/lib/games-portal";
import { LINK_STATE_UNREADABLE, gameRoles } from "@/lib/games-roles";
import type { PortalStepId } from "@/lib/games-portal.types";

/**
 * Steps 3, 4, 7 and 11: the four signed operations that create and configure a listing.
 *
 * Each of them is one signature over one digest, made in this browser after an explicit click. Nothing here
 * submits on mount, on a timer, or as a side effect of another step's success: a signature is an act.
 */

export default function CatalogSteps({ step }: { step: Extract<PortalStepId, "game" | "hosting" | "token" | "publish"> }) {
  switch (step) {
    case "game":
      return <GameStep />;
    case "hosting":
      return <HostingStep />;
    case "token":
      return <TokenStep />;
    default:
      return <PublishStep />;
  }
}

function NoGameYet() {
  return (
    <EmptyState title="No game on this chain yet">
      Register one in step 3. A game belongs to the chain it was registered on, and its id never changes.
    </EmptyState>
  );
}

function NotSignedIn() {
  return (
    <Callout tone="warning" title="The wallet is not ready to sign">
      Unlock the browser wallet in step 1. Every change here is signed with it; there is no server-side signer to
      fall back to.
    </Callout>
  );
}

/**
 * The owner's catalog is a session read. Without a session the page cannot tell "you have no games" from "nobody
 * has told it who you are", so it says the second thing instead of the first.
 */
function CatalogNeedsSession() {
  return (
    <Callout tone="warning" title="Sign in to see your games">
      The catalog this page edits is the owner&rsquo;s own view, read with the wallet session from step 1. Without
      it the service refuses the read, so whether this chain has a game is unknown — not empty. Nothing has been
      changed.
    </Callout>
  );
}

function GameStep() {
  const portal = usePortal();
  const submit = useSubmit();
  const [name, setName] = useState(portal.game?.name ?? "");
  const [description, setDescription] = useState(portal.game?.description ?? "");
  const [touched, setTouched] = useState(false);

  const nameIssue = nameProblem(name);
  const descriptionIssue = descriptionProblem(description);

  // The link keeps its own state: sharing one with "Save changes" would show a registration sentence beside a
  // signature it did not come from.
  const linkSubmit = useSubmit();

  /**
   * The two roles, each from the source that owns it — and the reason the link is or is not offered.
   *
   * The pool is not among these inputs on purpose: a funded runtime reads the same whether or not the listing is
   * linked, so it cannot answer this question.
   */
  const roles = gameRoles({
    walletAddress: portal.walletAddress,
    unlocked: portal.signer !== null,
    sessionLive: portal.phase === "live",
    sessionError: portal.sessionError,
    chainId: portal.chain?.id ?? null,
    chainOwner: portal.chain?.owner ?? null,
    chainOwnerIsAddress: portal.chain?.ownerKind === "address",
    chainProblem: portal.chainsError,
    registrant: portal.game?.createdBy || null,
    catalogProblem: portal.catalogError,
    needsSession: portal.catalogUnauthenticated,
  });

  const link = () =>
    linkSubmit.run(async () => {
      if (!portal.signer) throw new Error("Unlock the browser wallet to sign the link.");
      const body = await buildChessIdentityBody(portal.signer);
      const created = await linkChessIdentity(body);
      // `created: false` is the service saying the identical pair is already there, not a refusal.
      linkSubmit.setDone(
        created
          ? "The service made the link. The chess listing now answers as its runtime."
          : "The service reports this pair is already linked. Nothing was written, and the listing already answers as its runtime.",
      );
    });

  if (!portal.chain) {
    return (
      <Callout tone="warning" title="Choose an AppChain first">
        A game is registered against a chain, and the owner of that chain is the only key that can change it.
      </Callout>
    );
  }

  if (portal.catalogUnauthenticated) return <CatalogNeedsSession />;

  // The page already knows the ledger names someone else. Offering the form anyway would be offering a button
  // whose only possible outcome is a 403 — the stranger wallet saw exactly that in the browser rehearsal.
  if (portal.ownsChain === false) {
    return (
      <Callout tone="warning" title="A different key owns this chain">
        The ledger names another address as the owner of AppChain #{portal.chain.id}, so this wallet cannot
        register or edit its games. Every change is checked against the ledger, and the service refuses one signed
        by anyone else.
      </Callout>
    );
  }

  const register = () =>
    submit.run(async () => {
      if (!portal.signer) throw new Error("Unlock the browser wallet to sign the registration.");
      const stampProblem = proofTimestampProblem(Math.floor(Date.now() / 1000));
      if (stampProblem) throw new Error(stampProblem);
      const body = await buildRegisterGameBody(portal.signer, {
        chainId: portal.chain!.id,
        name,
        description,
      });
      const record = await registerGame(body);
      portal.adoptGame(record);
      submit.setDone(`Registered. The service assigned ${record.gameId}; it never changes.`);
    });

  const save = () =>
    submit.run(async () => {
      if (!portal.signer || !portal.game) throw new Error("Unlock the browser wallet to sign the change.");
      const body = await buildUpdateGameBody(portal.signer, {
        chainId: portal.game.chainId ?? portal.chain!.id,
        gameId: portal.game.gameId,
        name,
        description,
      });
      const record = await updateGame(portal.game.gameId, body);
      portal.adoptGame(record);
      submit.setDone("Saved. The listing name and description are what the service now holds.");
    });

  return (
    <div className="space-y-6">
      {!portal.signer && <NotSignedIn />}

      {portal.game && (
        <Panel title="Game identity" eyebrow="As the catalog records it">
          <KeyValue
            items={[
              { label: "Game id (permanent)", value: <span className="font-mono">{portal.game.gameId}</span>, copy: portal.game.gameId },
              { label: "Chain id", value: <span className="font-mono">{portal.game.chainId ?? "not reported"}</span> },
              {
                label: "Registered by",
                value: <span className="font-mono">{portal.game.createdBy || "not reported"}</span>,
                copy: portal.game.createdBy || undefined,
              },
              {
                label: "Registered at",
                value: portal.game.createdAt ? new Date(portal.game.createdAt * 1000).toISOString() : "not reported",
              },
              { label: "Operation status", value: portal.game.status === "unknown" ? "not reported" : portal.game.status },
              { label: "Validation", value: portal.game.validationScheme === "unknown" ? "not reported" : portal.game.validationScheme },
            ]}
          />
          <p className="mt-4 font-mono text-[10px] leading-5 text-platinum-muted">
            The id is assigned by the service and is the only identity a game has. The name is a label: it is not
            unique and nothing is authorised by it.
          </p>
        </Panel>
      )}

      {/* The same two facts the phone's administration screen shows, from the same two sources: the ledger's owner
          of the chain and the catalog's registrant of the listing. Neither is derived from the other, and a failed
          read is shown as a failed read rather than as an ownerless chain. */}
      <Panel title="Chain roles" eyebrow="Two addresses, two sources">
        <KeyValue
          items={[
            {
              label: "Chain owner (ledger)",
              value: (
                <span className="font-mono">{roles.chainOwner ? shortAddress(roles.chainOwner) : "not read"}</span>
              ),
              copy: roles.chainOwner ?? undefined,
            },
            {
              label: "Registered by (catalog)",
              value: (
                <span className="font-mono">
                  {roles.registrant ? shortAddress(roles.registrant) : "not reported"}
                </span>
              ),
              copy: roles.registrant ?? undefined,
            },
            {
              label: "This wallet",
              value: <span className="font-mono">{roles.wallet ? shortAddress(roles.wallet) : "—"}</span>,
            },
          ]}
        />
        <p className="mt-4 text-sm leading-6 text-platinum/70">{roles.note}</p>
      </Panel>

      <Panel
        title="Identity link"
        eyebrow="Ultra Chess only"
        actions={
          <Button variant="primary" disabled={!roles.mayLink} busy={linkSubmit.busy} onClick={() => void link()}>
            <Link2 className="h-3.5 w-3.5" aria-hidden="true" /> Link the chess listing
          </Button>
        }
      >
        <p className="max-w-prose text-sm leading-6 text-platinum/70">
          A listing&apos;s pool is judged under its runtime, so the link has to exist before a deposit means
          anything. One signature covers both roles, and the service checks it against the ledger&apos;s owner of
          the chain and the catalog&apos;s registrant of the listing.
        </p>
        {roles.linkProblem ? (
          <p role="status" className="mt-3 text-sm leading-6 text-platinum/85">
            {roles.linkProblem}
          </p>
        ) : null}
        <p className="mt-3 font-mono text-[10px] leading-5 text-platinum-muted">{LINK_STATE_UNREADABLE}</p>
        {linkSubmit.done ? (
          <p role="status" className="mt-3 border border-cyan-glow/40 bg-cyan-glow/[0.06] px-3 py-2 text-sm leading-6 text-platinum/85">
            {linkSubmit.done}
          </p>
        ) : null}
        {linkSubmit.error ? (
          <p role="alert" className="mt-3 border border-amber-300/40 bg-amber-300/[0.08] px-3 py-2 text-sm leading-6 text-platinum/85">
            {linkSubmit.error.message} ({linkSubmit.error.code})
          </p>
        ) : null}
      </Panel>

      <Panel
        title={portal.game ? "Edit the listing" : "Register the game"}
        eyebrow={portal.game ? undefined : "Step 3"}
        actions={
          <Button
            variant="primary"
            busy={submit.busy}
            onClick={() => {
              setTouched(true);
              if (nameIssue || descriptionIssue) return;
              void (portal.game ? save() : register());
            }}
          >
            {portal.game ? "Save changes" : "Register"}
          </Button>
        }
      >
        <div className="space-y-4">
          <Field
            label="Name"
            htmlFor="game-name"
            hint="Up to 64 characters. Shown in the catalog."
            error={touched ? nameIssue : null}
          >
            <TextInput
              id="game-name"
              value={name}
              maxLength={64}
              onChange={(event) => setName(event.target.value)}
              placeholder="Neon Drift"
              aria-invalid={Boolean(touched && nameIssue)}
            />
          </Field>
          <Field
            label="Description"
            htmlFor="game-description"
            hint="Up to 280 characters. Plain text."
            error={touched ? descriptionIssue : null}
          >
            <TextArea
              id="game-description"
              value={description}
              maxLength={280}
              onChange={(event) => setDescription(event.target.value)}
              placeholder="A racing game on AppChain 7."
            />
          </Field>

          {submit.error && <RefusalNotice message={submit.error.message} code={submit.error.code} />}
          {submit.done && (
            <p role="status" className="border border-cyan-glow/40 bg-cyan-glow/[0.06] px-3 py-2 text-sm leading-6 text-platinum/85">
              {submit.done}
            </p>
          )}
        </div>
      </Panel>

      {portal.games.length > 1 && (
        <Panel title="Other games on this chain" eyebrow="Switch the record you are editing">
          <ul className="space-y-2">
            {portal.games.map((row) => (
              <li key={row.gameId}>
                <button
                  type="button"
                  onClick={() => portal.selectGame(row.gameId)}
                  className="flex w-full items-center justify-between gap-3 border border-platinum/10 px-3 py-2 text-left font-mono text-[11px] text-platinum-muted hover:border-cyan-glow/50 hover:text-platinum focus:outline-none focus-visible:ring-2 focus-visible:ring-cyan-glow"
                >
                  <span className="truncate">{row.name || row.gameId}</span>
                  <span className="shrink-0 opacity-70">{row.gameId.slice(0, 8)}…</span>
                </button>
              </li>
            ))}
          </ul>
        </Panel>
      )}
    </div>
  );
}

const HOSTING_OPTIONS = [
  {
    id: "ultranet_hosted" as const,
    title: "UltraNet-hosted",
    body: "Runs on infrastructure UltraNet operates. Takes no endpoint.",
  },
  {
    id: "owner_hosted" as const,
    title: "Owner-hosted",
    body: "Your server, reached through one https endpoint on a public domain.",
  },
];

function HostingStep() {
  const portal = usePortal();
  const submit = useSubmit();
  const game = portal.game;

  const [hosting, setHosting] = useState(game?.hostingModel === "owner_hosted" ? "owner_hosted" : "ultranet_hosted");
  const [endpoint, setEndpoint] = useState(game?.endpoint ?? "");
  const [category, setCategory] = useState(game?.category ?? "other");

  const endpointIssue = hosting === "owner_hosted" ? endpointProblem(endpoint) : null;
  const categoryIssue = categoryProblem(category);

  if (!game) return portal.catalogUnauthenticated ? <CatalogNeedsSession /> : <NoGameYet />;

  const configure = () =>
    submit.run(async () => {
      if (!portal.signer) throw new Error("Unlock the browser wallet to sign the change.");
      const body = await buildConfigureDeploymentBody(portal.signer, {
        chainId: game.chainId ?? portal.chain!.id,
        gameId: game.gameId,
        hostingModel: hosting,
        endpoint: hosting === "owner_hosted" ? endpoint : null,
        category,
        // The configuration is whole-state, so the token model is carried over rather than reset. Step 7 is
        // where it is chosen.
        tokenModel: game.tokenModel === "unknown" ? "none" : game.tokenModel,
      });
      const record = await configureDeployment(game.gameId, body);
      portal.adoptGame(record);
      submit.setDone("Hosting accepted. The catalog now records where this game runs and its genre.");
    });

  return (
    <div className="space-y-6">
      {!portal.signer && <NotSignedIn />}

      <Panel
        title="Where the game runs"
        eyebrow="Step 4"
        actions={
          <Button
            variant="primary"
            busy={submit.busy}
            onClick={() => {
              if (endpointIssue || categoryIssue) {
                submit.setError({ message: endpointIssue ?? categoryIssue ?? "", code: "validation" });
                return;
              }
              void configure();
            }}
          >
            Sign and submit
          </Button>
        }
      >
        <div className="space-y-5">
          <fieldset>
            <legend className="font-mono text-[10px] uppercase tracking-[0.16em] text-platinum-muted">Hosting model</legend>
            <div className="mt-2 grid gap-3 sm:grid-cols-2">
              {HOSTING_OPTIONS.map((option) => {
                const selected = hosting === option.id;
                return (
                  <label
                    key={option.id}
                    className={`flex cursor-pointer items-start gap-3 border p-3 ${selected ? "border-cyan-glow bg-cyan-glow/[0.06]" : "border-platinum/10 hover:border-platinum/30"}`}
                  >
                    <input
                      type="radio"
                      name="hosting"
                      value={option.id}
                      checked={selected}
                      onChange={() => setHosting(option.id)}
                      className="mt-1 h-3.5 w-3.5 accent-cyan-glow"
                    />
                    <span className="min-w-0">
                      <span className="block font-mono text-[11px] uppercase tracking-[0.12em] text-platinum">
                        {option.title}
                      </span>
                      <span className="mt-1 block text-xs leading-5 text-platinum/70">{option.body}</span>
                    </span>
                  </label>
                );
              })}
            </div>
          </fieldset>

          {hosting === "owner_hosted" && (
            <Field
              label="Endpoint"
              htmlFor="hosting-endpoint"
              hint="https only, a public domain, no credentials, no query or fragment. This is where players are sent."
              error={endpointIssue}
            >
              <TextInput
                id="hosting-endpoint"
                value={endpoint}
                onChange={(event) => setEndpoint(event.target.value)}
                placeholder="https://play.example.com"
                inputMode="url"
                aria-invalid={Boolean(endpointIssue)}
              />
            </Field>
          )}

          <Field label="Genre" htmlFor="hosting-category" error={categoryIssue} hint="A closed set, so filtering means something.">
            <Select id="hosting-category" value={category} onChange={(event) => setCategory(event.target.value)}>
              {GAME_CATEGORIES.map((entry) => (
                <option key={entry} value={entry}>
                  {entry}
                </option>
              ))}
            </Select>
          </Field>

          {submit.error && <RefusalNotice message={submit.error.message} code={submit.error.code} />}
          {submit.done && (
            <p role="status" className="border border-cyan-glow/40 bg-cyan-glow/[0.06] px-3 py-2 text-sm leading-6 text-platinum/85">
              {submit.done}
            </p>
          )}

          <p className="font-mono text-[10px] leading-5 text-platinum-muted">
            Recorded now: {game.hostingModel === "unknown" ? "not reported" : game.hostingModel} ·{" "}
            {game.endpoint ?? "no endpoint"} · {game.category}
          </p>
        </div>
      </Panel>

      {game.endpointStatus !== "unknown" && (
        <Panel title="Endpoint observation" eyebrow="What the platform last saw">
          <p className="text-sm leading-6 text-platinum/70">
            {game.endpointStatus}
            {game.endpointCheckedAt ? ` · checked ${new Date(game.endpointCheckedAt * 1000).toISOString()}` : ""}
            {game.endpointDetail ? ` · ${game.endpointDetail}` : ""}
          </p>
        </Panel>
      )}
    </div>
  );
}

const TOKEN_DESCRIPTIONS: Record<TokenModel, string> = {
  none: "Free to play. No ULTRA enters or leaves the game.",
  entry: "An ULTRA entry payment is declared. Declaring it is not enabling it.",
  reward: "ULTRA rewards for verified wins are declared. Declaring them is not enabling them.",
  entry_and_reward: "Both are declared. Both remain off until they are enabled by the platform.",
};

function TokenStep() {
  const portal = usePortal();
  const submit = useSubmit();
  const game = portal.game;
  const [model, setModel] = useState<TokenModel>(
    game && game.tokenModel !== "unknown" ? game.tokenModel : "none",
  );

  if (!game) return portal.catalogUnauthenticated ? <CatalogNeedsSession /> : <NoGameYet />;

  if (!portal.configured) {
    return (
      <Callout tone="warning" title="Finish step 4 first">
        Hosting and the token model are one signed configuration. Choose where the game runs, then declare what it
        does with ULTRA — the second submission carries the first one&apos;s values forward.
      </Callout>
    );
  }

  const declare = () =>
    submit.run(async () => {
      if (!portal.signer) throw new Error("Unlock the browser wallet to sign the declaration.");
      if (game.hostingModel === "unknown") {
        throw new Error("The catalog did not report a hosting model, so a configuration cannot be rebuilt from it. Redo step 4.");
      }
      const body = await buildConfigureDeploymentBody(portal.signer, {
        chainId: game.chainId ?? portal.chain!.id,
        gameId: game.gameId,
        hostingModel: game.hostingModel,
        endpoint: game.hostingModel === "owner_hosted" ? (game.endpoint ?? "") : null,
        category: game.category,
        tokenModel: model,
      });
      const record = await configureDeployment(game.gameId, body);
      portal.adoptGame(record);
      submit.setDone(`Declared ${model}. This is a declaration: the deployment's flags decide whether any of it is enabled.`);
    });

  return (
    <div className="space-y-6">
      {!portal.signer && <NotSignedIn />}

      <Callout tone="info" title="A declared model is not an enabled one">
        This records intent. Whether an entry payment or a payout can actually happen is decided by the deployment
        and by whether an approved verifier is linked — the catalog will say &ldquo;declared — not enabled&rdquo;
        until both are true.
      </Callout>

      <Panel
        title="ULTRA model"
        eyebrow="Step 7"
        actions={
          <Button variant="primary" busy={submit.busy} onClick={() => void declare()}>
            Sign and declare
          </Button>
        }
      >
        <fieldset>
          <legend className="sr-only">Token model</legend>
          <div className="space-y-2">
            {TOKEN_MODELS.map((entry) => {
              const selected = model === entry;
              return (
                <label
                  key={entry}
                  className={`flex cursor-pointer items-start gap-3 border p-3 ${selected ? "border-cyan-glow bg-cyan-glow/[0.06]" : "border-platinum/10 hover:border-platinum/30"}`}
                >
                  <input
                    type="radio"
                    name="token-model"
                    value={entry}
                    checked={selected}
                    onChange={() => setModel(entry)}
                    className="mt-1 h-3.5 w-3.5 accent-cyan-glow"
                  />
                  <span className="min-w-0">
                    <span className="block font-mono text-[11px] uppercase tracking-[0.12em] text-platinum">{entry}</span>
                    <span className="mt-1 block text-xs leading-5 text-platinum/70">{TOKEN_DESCRIPTIONS[entry]}</span>
                  </span>
                </label>
              );
            })}
          </div>
        </fieldset>

        <div className="mt-4 space-y-3">
          <p className="font-mono text-[10px] leading-5 text-platinum-muted">
            Recorded now: {game.tokenModel === "unknown" ? "not reported" : game.tokenModel} · hosting{" "}
            {game.hostingModel} · {game.category}
          </p>
          {tokenModelProblem(model) && <p className="text-xs text-amber-300">{tokenModelProblem(model)}</p>}
          {submit.error && <RefusalNotice message={submit.error.message} code={submit.error.code} />}
          {submit.done && (
            <p role="status" className="border border-cyan-glow/40 bg-cyan-glow/[0.06] px-3 py-2 text-sm leading-6 text-platinum/85">
              {submit.done}
            </p>
          )}
        </div>
      </Panel>
    </div>
  );
}

function PublishStep() {
  const portal = usePortal();
  const submit = useSubmit();
  const game = portal.game;

  if (!game) return portal.catalogUnauthenticated ? <CatalogNeedsSession /> : <NoGameYet />;

  const prerequisites = [
    { label: "Hosting and genre configured", ok: portal.configured },
    {
      label: "An owner-hosted game has an endpoint",
      ok: game.hostingModel !== "owner_hosted" || Boolean(game.endpoint),
    },
    {
      label:
        game.tokenModel === "none"
          ? "Declares no ULTRA, so no verifier is required"
          : "Declares ULTRA and has an approved verifier linked",
      ok: game.tokenModel === "none" || Boolean(game.adapterRef),
    },
    { label: "The game is active (not disabled)", ok: game.status !== "disabled" },
  ];
  const ready = prerequisites.every((entry) => entry.ok);

  const change = (published: boolean) =>
    submit.run(async () => {
      if (!portal.signer) throw new Error("Unlock the browser wallet to sign the change.");
      const body = await buildPublishGameBody(portal.signer, {
        chainId: game.chainId ?? portal.chain!.id,
        gameId: game.gameId,
        published,
      });
      const record = await setPublished(game.gameId, body);
      portal.adoptGame(record);
      submit.setDone(
        published
          ? "Published. The game is offered in the catalog as of this moment."
          : "Withdrawn. The record is kept; the listing is gone from the catalog.",
      );
    });

  return (
    <div className="space-y-6">
      {!portal.signer && <NotSignedIn />}

      <Panel title="Publication" eyebrow="Step 11">
        <KeyValue
          items={[
            {
              label: "State",
              value: game.publishedAt === null
                ? "Registered, not published — players cannot see it"
                : `Published since ${new Date(game.publishedAt * 1000).toISOString()}`,
            },
            { label: "Operation status", value: game.status === "unknown" ? "not reported" : game.status },
          ]}
        />

        <ul className="mt-5 space-y-2">
          {prerequisites.map((entry) => (
            <li key={entry.label} className="flex items-start gap-2 text-sm leading-6">
              {entry.ok ? (
                <CircleDot className="mt-1 h-3.5 w-3.5 shrink-0 text-cyan-glow" aria-hidden="true" />
              ) : (
                <Circle className="mt-1 h-3.5 w-3.5 shrink-0 text-amber-300" aria-hidden="true" />
              )}
              <span className={entry.ok ? "text-platinum/70" : "text-amber-200"}>{entry.label}</span>
            </li>
          ))}
        </ul>
        <p className="mt-3 font-mono text-[10px] leading-5 text-platinum-muted">
          These are the conditions the service checks. It re-checks them itself and refuses with its own reason;
          this list is what the record shows, not a promise that a click will succeed.
        </p>

        <div className="mt-5 flex flex-wrap gap-3">
          <Button variant="primary" busy={submit.busy} disabled={game.publishedAt !== null || !ready} onClick={() => void change(true)}>
            {game.publishedAt !== null ? "Already published" : "Publish"}
          </Button>
          <Button variant="danger" busy={submit.busy} disabled={game.publishedAt === null} onClick={() => void change(false)}>
            {game.publishedAt === null ? "Not published" : "Withdraw"}
          </Button>
        </div>

        {submit.error && (
          <div className="mt-4">
            <RefusalNotice message={submit.error.message} code={submit.error.code} />
          </div>
        )}
        {submit.done && (
          <p role="status" className="mt-4 border border-cyan-glow/40 bg-cyan-glow/[0.06] px-3 py-2 text-sm leading-6 text-platinum/85">
            {submit.done}
          </p>
        )}
      </Panel>

      <Callout tone="info" title="Publishing is not launching on UltraNet infrastructure">
        Publication puts the game in the catalog. An UltraNet-hosted game still has no hosted runtime on this
        deployment, and this portal cannot create one.
      </Callout>
    </div>
  );
}

/** An address shortened for a row, with the whole value still offered by the copy button beside it. */
function shortAddress(address: string): string {
  return address.length > 20 ? `${address.slice(0, 10)}…${address.slice(-8)}` : address;
}
