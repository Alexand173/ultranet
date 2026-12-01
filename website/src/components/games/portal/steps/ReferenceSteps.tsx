"use client";

import { usePortal } from "@/components/games/portal/portal-context";
import { Callout, CodeBlock, EmptyState, KeyValue, Panel } from "@/components/games/portal/PortalUi";
import type { PortalStepId } from "@/lib/games-portal.types";

/**
 * Steps 5, 6 and 10: the three that only document or report.
 *
 * None of them has a control that changes anything, and that is deliberate rather than unfinished. A button here
 * would have to do something, and there is nothing these three are allowed to do: the SDK step has no package to
 * install, the events step is a wire contract a player's client signs, and anchoring is an L1 operator action
 * this page has no business taking.
 */

export default function ReferenceSteps({ step }: { step: Extract<PortalStepId, "sdk" | "events" | "anchoring"> }) {
  switch (step) {
    case "sdk":
      return <SdkStep />;
    case "events":
      return <EventsStep />;
    default:
      return <AnchoringStep />;
  }
}

function SdkStep() {
  return (
    <div className="space-y-6">
      <Callout tone="info" title="There is no games SDK package to install">
        The games service is HTTP. This repository ships no npm or NuGet client for it, and this page will not
        pretend otherwise: the snippets below are the actual requests, and the owner-side signer is the
        <span className="font-mono"> ultranet-game-dev </span>
        command, which builds the same bodies this portal does.
      </Callout>

      <Panel title="Read the contract" eyebrow="Step 5">
        <div className="space-y-4">
          <CodeBlock
            caption="status — the rules in force"
            code={`curl -s "$GAMES/api/games/status" \\
  -H "Accept: application/json"`}
          />
          <CodeBlock
            caption="the public catalog"
            code={`# every published, active game
curl -s "$GAMES/api/games/explore" -H "Accept: application/json"

# one of them, for its own page
curl -s "$GAMES/api/games/explore/<game_id>" -H "Accept: application/json"

# filtered by the closed genre set, and by name/description text
curl -s "$GAMES/api/games/explore?category=racing&q=drift"`}
          />
          <CodeBlock
            caption="a published game, in the shape a storefront needs"
            code={`{
  "success": true,
  "games": [
    {
      "game_id": "0123456789abcdef0123456789abcdef",
      "chain_id": 7,
      "name": "Neon Drift",
      "description": "A racing game on AppChain 7.",
      "category": "racing",
      "hosting_model": "owner_hosted",
      "endpoint": "https://play.example.com",
      "token_model": "none",
      "results_verified": false,
      "published_at": 1764000000,
      "endpoint_status": "unknown",
      "endpoint_checked_at": null,
      "endpoint_source": null
    }
  ],
  "economics": { "entry_payments_enabled": false, "rewards_enabled": false }
}`}
          />
        </div>
        <p className="mt-4 text-sm leading-6 text-platinum/70">
          <span className="font-mono text-[11px]">endpoint_status</span> is <span className="font-mono text-[11px]">unknown</span>{" "}
          until the platform has probed the endpoint. Treat it as unverified, not as healthy — the storefront withholds
          the launch button when the last observation was a failure.
        </p>
      </Panel>

      <Panel title="Signing an owner action" eyebrow="What the service expects">
        <p className="text-sm leading-6 text-platinum/70">
          Every change carries <span className="font-mono text-[11px]">nonce</span>,{" "}
          <span className="font-mono text-[11px]">timestamp</span>,{" "}
          <span className="font-mono text-[11px]">public_key</span> and{" "}
          <span className="font-mono text-[11px]">signature</span> in the body — there is no authorization header for
          owner actions. The digest is over the final values, so changing any covered field invalidates the
          signature. This portal builds it in <span className="font-mono text-[11px]">src/lib/games-admin.ts</span>,
          and the reference CLI builds the same bytes.
        </p>
        <div className="mt-4">
          <CodeBlock
            caption="the v2 digest (configure, publish)"
            code={`SHA3-256("UltraNet/game-admin/v2"
        || lp(action)          "configure" | "publish"
        || u32le(chain_id)
        || lp(game_id)
        || lp(hosting_model)   "" where the action does not use it
        || lp(endpoint)
        || lp(category)
        || lp(token_model)
        || lp(published)       "true" | "false"
        || lp(nonce)           16-64 lowercase hex
        || u64le(timestamp))   within 300 s of the service`}
          />
        </div>
      </Panel>
    </div>
  );
}

function EventsStep() {
  return (
    <div className="space-y-6">
      <Callout tone="warning" title="Two signatures, and they are not optional">
        A resignation needs exactly one: the player who resigns. An agreed draw needs exactly two: one from each
        player, over the same digest. One signature for a draw is refused, and so is the same wallet signing twice.
      </Callout>

      <Panel title="What an event asserts" eyebrow="POST /api/games/events">
        <div className="space-y-4 text-sm leading-6 text-platinum/70">
          <p>
            An event reports how a match ended without replaying it. The payload is the same{" "}
            <span className="font-mono text-[11px]">result/v1</span> bytes a result submission carries, committed to
            by a state commitment the service recomputes — a payload that does not match its commitment is refused
            before any signature is checked.
          </p>
          <CodeBlock
            caption="an agreed draw — two proofs, one per player"
            code={`{
  "game_id": "0123456789abcdef0123456789abcdef",
  "chain_id": 7,
  "match_id": "match-001",
  "kind": "draw_agreed",
  "side": 0,
  "payload": "<result/v1 bytes, hex>",
  "state_commitment": "<32 bytes, hex>",
  "white": "<white address, 64 hex>",
  "black": "<black address, 64 hex>",
  "nonce": "<16-64 hex>",
  "timestamp": 1764000000,
  "proofs": [
    { "public_key": "<white's, hex>", "signature": "<hex>" },
    { "public_key": "<black's, hex>", "signature": "<hex>" }
  ]
}`}
          />
          <CodeBlock
            caption="a resignation — one proof, from the side that resigns"
            code={`{
  "game_id": "0123456789abcdef0123456789abcdef",
  "chain_id": 7,
  "match_id": "match-001",
  "kind": "resign",
  "side": 1,
  "payload": "<result/v1 bytes, hex>",
  "state_commitment": "<32 bytes, hex>",
  "white": "<white address>",
  "black": "<black address>",
  "nonce": "<16-64 hex>",
  "timestamp": 1764000000,
  "proofs": [ { "public_key": "<black's, hex>", "signature": "<hex>" } ]
}`}
          />
          <p className="font-mono text-[10px] leading-5 text-platinum-muted">
            side 0 = white, 1 = black. The message carries the side byte only for a resignation; a draw has no side,
            which is why both players sign the same digest.
          </p>
        </div>
      </Panel>

      <Panel title="What the service refuses" eyebrow="And what it does not claim">
        <ul className="space-y-2 text-sm leading-6 text-platinum/70">
          <li>· A signature from anyone other than the player named for that side — including a valid signature from the wrong player.</li>
          <li>· A draw signed once, or signed twice by the same wallet.</li>
          <li>· A match that is not active, or an event for a match that does not exist.</li>
          <li>· A second event for a match that already has one.</li>
          <li>· A payload whose commitment does not match the bytes sent.</li>
          <li>· A position the referee already judged decided.</li>
        </ul>
        <p className="mt-4 text-sm leading-6 text-platinum/70">
          A recorded event answers <span className="font-mono text-[11px]">authenticated: true</span> and{" "}
          <span className="font-mono text-[11px]">verified: false</span>. It is an assertion by the players, not a
          verdict by a module, and nothing about it is payable. A game without a referee has no events at all.
        </p>
      </Panel>
    </div>
  );
}

const AVAILABILITY_TEXT: Record<string, string> = {
  "not-implemented":
    "Anchoring is not available for this chain: the node offers no anchoring mechanism here, so no day root is being written to L1, and nothing on this page can start it.",
  "test-only":
    "This node reports anchoring as test-only: it runs against test infrastructure, not the production ledger.",
  production:
    "This node reports anchoring as available. Whether a given day has been anchored is a separate fact, read from the anchor index.",
};

function AnchoringStep() {
  const portal = usePortal();

  if (!portal.chain) {
    return (
      <EmptyState title="Choose an AppChain">
        Anchoring status belongs to a chain. Select one in step 2 to see what the node reports for it.
      </EmptyState>
    );
  }

  const availability = portal.chain.anchorAvailability;
  const text = AVAILABILITY_TEXT[availability] ?? "The node reported an anchoring state this page does not recognise, so nothing is claimed about it.";

  return (
    <div className="space-y-6">
      <Callout tone={availability === "not-implemented" ? "warning" : "info"} title={`Anchoring: ${availability}`}>
        {text}
      </Callout>

      <Panel title="What the ledger says about this chain" eyebrow="Step 10">
        <KeyValue
          items={[
            { label: "Chain id", value: <span className="font-mono">{portal.chain.id}</span> },
            { label: "Anchors recorded", value: portal.chain.anchorCount === null ? "not reported" : String(portal.chain.anchorCount) },
            {
              label: "Latest anchor",
              value: portal.chain.latestAnchorAt
                ? new Date(portal.chain.latestAnchorAt * 1000).toISOString()
                : "none reported",
            },
            { label: "Proof scheme", value: portal.chain.proofScheme || "not reported" },
          ]}
        />
      </Panel>

      <Panel title="Why there is no control here">
        <div className="space-y-3 text-sm leading-6 text-platinum/70">
          <p>
            Anchoring is an operator action on L1, authorised by the chain&apos;s own rules. There is no public
            endpoint for it, no operator route in this portal, and no way for a page to trigger it — adding one
            would be adding a new authority, which this stage does not do.
          </p>
          <p>
            What this step can honestly report is the availability the node publishes and the anchor figures in the
            ledger. An anchor index entry is evidence that a root was submitted; it is not a statement of finality,
            and this page does not upgrade it into one.
          </p>
        </div>
      </Panel>
    </div>
  );
}
