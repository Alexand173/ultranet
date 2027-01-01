# A `result/v2` verifier against the `result/v1` reports both clients already send

Written 2027-01-01, before chess was activated. It answers one question that the activation depends on and that no
test held until it was written down: **does an approved verifier that declares `input_schema: result/v2` judge a
`result/v1` payload?**

The answer is yes on the solo path and no on the signed-event path, and the difference is not about the schema column.
Both halves are pinned by tests, named below.

## What the code does

`input_schema` is stored, echoed by the public view, and never read on a result path. `grep input_schema` over
`service.rs`, `store.rs`, `runner.rs` and `adapters.rs` finds only the struct field and the view. The two things a
receipt actually depends on are:

| decision | where | what it compares |
| --- | --- | --- |
| is there a referee for this result? | `service.rs` `approved_referee` | game id, chain id, version, **module hash** (`Verifier::authorises`) |
| can the referee read this payload? | `service.rs` `chess_layout` | the payload's own version byte: `1` → 15/11/13, `2` → 16/12/14 |

So the row's declared schema and the payload's version never meet. The referee is what reads the payload, and it reads
both versions: nineteen of the twenty-four vectors in `deploy/games-gate2/p3-2/submission-body.json` carry a v1
payload, and `verifier_approve` executes every vector before it approves anything.

## The solo path — verified

`POST /api/games/chess/results` accepts v1 and v2 (`chess_layout`), runs the embedded referee over the payload, and
sets `verified` when `approved_referee` returns a row. Nothing compares the payload version with the row.

Pinned by `games::tests::chess_verified::a_result_v1_payload_is_judged_by_a_verifier_that_declares_result_v2`:
an approved row declaring `result/v2` that names the shipped referee, and a `result/v1` scholar's mate, produce
`verified: true`, `outcome: rewarded`, `reward_units: 100`. That is the case production creates — the registry row
declares what the package declares, and the website and the phone send v1.

## The signed-event path — v1 only, by design

`POST /api/games/events` refuses a v2 payload by name (`service.rs`, "a signed chess event carries result/v1;
result/v2 must be reported where the mode is named"). The reason is the event ABI: an event carries `game_id`,
`chain_id`, `match_id`, `kind`, `side`, `payload`, `state_commitment` and the proofs — **no mode**. A v2 payload
encodes a ruleset byte, and a route that cannot say which ruleset it is judging cannot check the byte against
anything.

Consequences, stated plainly:

* Classic and Random PvP results travel as v1 events, are judged by the same approved referee, and are verified —
  the row's `result/v2` declaration is irrelevant here too.
* An Anti-Chess PvP result travels as a **v2** event, and the event route now knows which ruleset it is judging
  (below).

## Decided: Anti-Chess PvP is played, declared under its own domain

**The decision is taken, and it is the second option of the two this document used to offer.** Anti-Chess PvP is
played, and the ruleset travels in the declaration rather than in the event.

The event route was not changed. Instead the *match* names its ruleset, because the ruleset has to be agreed **before
the first move** and covered by both players' signatures — a field on the ending would let one player settle under
rules the other never accepted:

| layer | what was added |
| --- | --- |
| declaration | `UltraNet/game-match/v2`: the v1 message plus `lp(mode)` between `black` and `nonce`. `v1` is untouched and still means Classic, so every signature either client already builds still verifies |
| match row | `matches.mode`, schema 30, `classic` or `anti`, default `classic`: every match that existed before it was Classic, because a match had no way to say anything else |
| transcript | a Classic match is replayed as `result/v1` byte for byte; an Anti match as `result/v2` with variant 2, so the referee applies the anti rules instead of the standard ones |
| event route | reads the mode from the match row: a Classic match takes v1 only, an Anti match v2 only with the anti variant. Neither version is judged under the other's rules |
| receipt | `wins.detail.mode` on both routes, which is what makes a PvP win part of a closable day (`results_roots` requires it) and `judged_by` on both |

Random stays solo-only: a match carries no start position, and a Random game is played from one the service issues to
one wallet for one day.

Pinned by `games::matches::a_declaration_that_names_its_ruleset_is_pinned_for_the_clients`,
`games::tests::chess_verified::{a_v2_declaration_fixes_the_mode_and_a_v1_acceptance_cannot_join_it,
an_anti_transcript_is_judged_by_the_anti_rules_and_the_classic_one_is_not,
an_anti_result_is_refused_as_result_v1_and_unpaid_until_a_referee_is_approved}`, and the same two digests in
`website/src/lib/match-signing.test.ts` and `ChessResignationTest.the_ruleset_a_declaration_names_is_its_own_domain`.

**Anti-Chess PvP with no approved referee is recorded and worth nothing, permanently.** The receipt is a `wins` row
with `verified 0`, `outcome recorded`, `reason unverified`, `reward_units 0` and `detail.judged_by "none"`; nothing
rewrites it, the chess-wide unique index means the same game can never be reported into a second row, and an approval
changes nothing about a result already recorded (`an_anti_result_is_refused_as_result_v1_and_unpaid_until_a_referee_is_approved`
and `a_result_recorded_unpaid_does_not_become_payable_when_a_referee_is_approved_later`).

## Checked against both clients, not just the service

The test above says the service judges a v1 payload under a v2 row. It says nothing about whether the website and the
phone *send* the right bytes, which is a separate question with a separate failure mode: a client that writes v2 at
v1's offsets produces a payload the service reads as a different game, and the receipt comes back as a refusal that
looks like a bad game.

Three pins close that, one per layer:

| layer | what it pins | where |
| --- | --- | --- |
| website | the classic payload is the literal `010203000000204e000000000004000d15003424000e1e003b1f00`; each mode builds the version `MODE_RULES` asks for (Classic v1, Random v2 variant 1, Anti v2 variant 2); a PvP ending is v1 | `website/src/lib/chess-result.test.ts`, "what each screen sends" |
| phone | the same classic literal from `ChessPayload.encode`; the same per-mode version and variant byte | `ChessResignationTest.the_classic_game_is_the_bytes_the_web_suite_and_the_referee_pin`, `…every_mode_names_its_ruleset_where_its_version_puts_it` |
| service | that literal is *replayed*: the board is read as a loss for White after four plies; the anti literal is read as variant 2 at offset 11; a v2 Random win verifies and pays | `games::tests::chess_verified::{the_classic_payload_both_clients_write_is_replayed_by_the_service, the_v2_payload_both_clients_write_is_read_at_v2s_offsets, a_v2_win_is_judged_and_paid_like_a_v1_win}` |

Two clients agreeing with each other would prove nothing — they could share a mistake. Both agreeing with the referee
that judges them is the claim that matters, and the literals make it checkable by hand.

## What is not a second referee

`src/chess` used to carry `adapter_payload` and `verify_canonical`: a native frame writer and a native replay of the
chess rules over that frame, with its own `PAYLOAD_VERSION = 1`. Nothing called either of them — a chess result is
judged by the embedded wasm module through `GamesService::board_record`, on both paths — and the constant was mistaken
for the `result/v1`/`result/v2` version it never was. It was the frame version of a different format, which the runner
builds itself (`games::runner::split_input`, ABI 1).

Both were deleted rather than gated: a test-only copy keeps the same trap one build flag quieter. The version that
matters for a frame is `games::adapter::ABI_VERSION`, in one place, and `result/v1`/`result/v2` are decided by
`chess_layout`, in another. `src/chess` now owns rules and nothing else.

## One authority for the money

Neither client computes a payout. The website reads `outcome`, `reward_units` and `duplicate` from the report answer
(`chess-report.ts`), and the phone reads the same fields from the same answer (`GamesApi.reward_units`). Whether chess
pays at all is the service's answer too: `status` reports `verified`, `verifier_approved` and
`verifier_matches_runtime` per game, and the receipt is written by the same `approved_referee` lookup on both paths.

So "the site promises a payment the phone does not make" cannot happen by the clients drifting: it would need the
service to answer two clients differently for the same game, and there is one service. What the clients can do is
*describe* it differently, which is why the words around a receipt are pinned by the same tests that pin the receipt.
