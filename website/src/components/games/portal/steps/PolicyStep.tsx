"use client";

import { useId, useState } from "react";
import { usePortal } from "@/components/games/portal/portal-context";
import {
  Button,
  Callout,
  Field,
  KeyValue,
  Panel,
  RefusalNotice,
  Select,
  TextInput,
} from "@/components/games/portal/PortalUi";
import { useSubmit } from "@/components/games/portal/use-submit";
import { POLICY_OUTCOMES, MAX_REWARDED_PER_GAME_PER_DAY, MAX_REWARDED_PER_PLAYER_PER_DAY, MAX_REWARD_UNITS } from "@/lib/games-admin";
import {
  buildPoolPolicyBody,
  policySummary,
  policyTermsProblem,
  proofTimestampProblem,
  type PolicyTermsInput,
} from "@/lib/games-admin-signing";
import { proposePoolPolicy } from "@/lib/games-portal";
import type { PolicyOutcome } from "@/lib/games-admin";

/**
 * The second half of step 12: what this game's pool pays for.
 *
 * It is a panel inside the reward-pool step rather than a step of its own on purpose. The rail's statuses are
 * derived from what the service reports, and a policy has **no read route** at all — a nav entry would have to show
 * a status nothing can answer. Here the two halves sit together, in the order the service accepts them: fund the
 * pool, then say what it promises.
 *
 * The signature is made by the same unlocked browser wallet the claim above uses (`portal.signer`), over a digest
 * built in `games-admin-signing.ts`. The terms are prefilled with the decided Grid policy so the string that gets
 * signed is visible before the click; it is that string, not the fields, that the signature covers.
 *
 * A proposal pays nothing. The row is stored as `proposed` and `promised_reward` answers only once an operator
 * approves it, which is an authority this page does not hold.
 */

/** The decided Grid terms, as the starting point of the form. Every value is editable. */
const DEFAULT_TERMS = {
  rewardUnits: "30",
  eligibleOutcomes: "win" as PolicyOutcome,
  perPlayerPerDay: "1",
  perGamePerDay: "500",
};

/** A typed field, read as a number. Empty is `NaN` so the checks name it rather than treating it as zero. */
function parse(value: string): number {
  const trimmed = value.trim();
  return trimmed === "" ? Number.NaN : Number(trimmed);
}

/** How a paid outcome reads in a sentence, without pretending the three literals are interchangeable. */
function outcomeLabel(outcome: string): string {
  if (outcome === "tie") return "a tie";
  if (outcome === "win,tie") return "a win or a tie";
  return "a win";
}

export default function PolicyStep() {
  const portal = usePortal();
  const submit = useSubmit();
  const fieldId = useId();

  const [rewardUnits, setRewardUnits] = useState(DEFAULT_TERMS.rewardUnits);
  const [outcome, setOutcome] = useState<PolicyOutcome>(DEFAULT_TERMS.eligibleOutcomes);
  const [perPlayerPerDay, setPerPlayerPerDay] = useState(DEFAULT_TERMS.perPlayerPerDay);
  const [perGamePerDay, setPerGamePerDay] = useState(DEFAULT_TERMS.perGamePerDay);

  const terms: PolicyTermsInput = {
    rewardUnits: parse(rewardUnits),
    eligibleOutcomes: outcome,
    perPlayerPerDay: parse(perPlayerPerDay),
    perGamePerDay: parse(perGamePerDay),
    // From the approval onwards. The service activates a policy at the later of this and the moment it was decided,
    // so 0 means "as soon as an operator approves it" rather than a date in 1970.
    effectiveFrom: 0,
  };
  const termsProblem = policyTermsProblem(terms);
  const summary = termsProblem ? null : policySummary(terms);

  const propose = () =>
    submit.run(async () => {
      if (!portal.signer) throw new Error("Unlock the browser wallet to sign the proposal.");
      if (!portal.poolGameId) throw new Error(portal.poolIdProblem ?? "This game's pool cannot be named from its record.");
      const problem = policyTermsProblem(terms);
      if (problem) throw new Error(problem);
      const stampProblem = proofTimestampProblem(Math.floor(Date.now() / 1000));
      if (stampProblem) throw new Error(stampProblem);

      const body = await buildPoolPolicyBody(portal.signer, {
        chainId: portal.game?.chainId ?? portal.chain!.id,
        gameId: portal.poolGameId,
        terms,
      });
      const stored = await proposePoolPolicy(portal.poolGameId, body);
      submit.setDone(
        `Proposed version ${stored.version}: ${stored.rewardUnits} units for ${outcomeLabel(stored.eligibleOutcomes)}, ` +
          `${stored.perPlayerPerDay} a day per player and ${stored.perGamePerDay} a day per game. The service holds ` +
          `it as ${stored.status}, so nothing is paid until an operator approves it.`,
      );
    });

  return (
    <div className="space-y-6">
      <Panel title="Reward policy" eyebrow="Proposed by the owner, approved by the platform">
        {!portal.signer && (
          <Callout tone="warning" title="The wallet is not ready to sign">
            Unlock the browser wallet in step 1. The proposal is signed with it, and the terms below are only a
            draft until it is.
          </Callout>
        )}

        <div className="grid gap-4 sm:grid-cols-2">
          <Field
            label="Reward per paid outcome"
            htmlFor={`${fieldId}-reward`}
            hint={`Base units, ${1}–${MAX_REWARD_UNITS}. A finished Grid day pays this once, after ten boards.`}
            error={termsProblem && Number.isNaN(terms.rewardUnits) ? termsProblem : null}
          >
            <TextInput
              id={`${fieldId}-reward`}
              value={rewardUnits}
              inputMode="numeric"
              autoComplete="off"
              onChange={(event) => {
                setRewardUnits(event.target.value);
                submit.setError(null);
              }}
            />
          </Field>

          <Field
            label="Paid outcomes"
            htmlFor={`${fieldId}-outcome`}
            hint="A loss, a cancellation or an invalid result never pays, whatever is chosen here."
          >
            <Select
              id={`${fieldId}-outcome`}
              value={outcome}
              onChange={(event) => {
                setOutcome(event.target.value as PolicyOutcome);
                submit.setError(null);
              }}
            >
              {POLICY_OUTCOMES.map((value) => (
                <option key={value} value={value}>
                  {outcomeLabel(value)}
                </option>
              ))}
            </Select>
          </Field>

          <Field
            label="Rewards per player per day"
            htmlFor={`${fieldId}-player`}
            hint={`1–${MAX_REWARDED_PER_PLAYER_PER_DAY}. Counts rewards, not units.`}
          >
            <TextInput
              id={`${fieldId}-player`}
              value={perPlayerPerDay}
              inputMode="numeric"
              autoComplete="off"
              onChange={(event) => {
                setPerPlayerPerDay(event.target.value);
                submit.setError(null);
              }}
            />
          </Field>

          <Field
            label="Rewards per game per day"
            htmlFor={`${fieldId}-game`}
            hint={`1–${MAX_REWARDED_PER_GAME_PER_DAY}. The ceiling on how fast a day can drain this pool.`}
          >
            <TextInput
              id={`${fieldId}-game`}
              value={perGamePerDay}
              inputMode="numeric"
              autoComplete="off"
              onChange={(event) => {
                setPerGamePerDay(event.target.value);
                submit.setError(null);
              }}
            />
          </Field>
        </div>

        {/* What the wallet will actually sign. Shown before the click because the signature covers this string, not
            the four fields above: a value the form accepts but the string mis-states would be refused as
            `proof_invalid`, which reads like a key problem. */}
        <div
          role="status"
          aria-live="polite"
          className="mt-4 border border-platinum/10 bg-ink-black px-3 py-2"
        >
          <p className="font-mono text-[10px] uppercase tracking-[0.14em] text-platinum-muted">
            The string this signature covers
          </p>
          <p className="mt-1 break-all font-mono text-sm text-cyan-glow">
            {summary ?? "Not signable yet"}
          </p>
          {termsProblem && <p className="mt-1 text-sm leading-6 text-amber-100">{termsProblem}</p>}
        </div>

        <div className="mt-4">
          <KeyValue
            items={[
              {
                label: "Takes effect",
                value: <span className="text-platinum/70">when an operator approves it</span>,
              },
              {
                label: "Pool it is filed under",
                value: <span className="font-mono">{portal.poolGameId ?? "not resolved"}</span>,
                copy: portal.poolGameId ?? undefined,
              },
            ]}
          />
        </div>

        <div className="mt-4 flex flex-wrap items-center gap-3">
          <Button
            variant="primary"
            busy={submit.busy}
            disabled={!portal.signer || !portal.poolGameId || termsProblem !== null}
            onClick={() => void propose()}
          >
            Sign and propose
          </Button>
        </div>

        {submit.error && (
          <div className="mt-4">
            <RefusalNotice message={submit.error.message} code={submit.error.code} />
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

      <Callout tone="info" title="A proposal pays nothing by itself">
        The terms are stored as a version and stay inert until an operator approves them, and approval needs the pool
        to cover at least one reward at this level — which the deposit above provides. Even then nothing is paid
        while the deployment&rsquo;s pays flag for this game is off. This page can propose; it cannot approve, and it
        cannot read a policy back: the service has no route for that, so the version and status above are the reply
        to this signature.
      </Callout>
    </div>
  );
}
