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
* An **Anti-Chess PvP** result cannot be reported at all: Anti-Chess requires a v2 payload (v1 has no way to name the
  ruleset), and the event route refuses v2.

## Open decision

Anti-Chess PvP is the one case that cannot be closed by a verifier approval. Either:

1. **Anti-Chess PvP waits.** Nothing changes; the service refuses a v2 event and says why. This is the current state
   and needs no code.
2. **The event learns the mode.** Add a mode field to the signed event (service struct, event preimage and domain,
   both clients, the pinned preimages in `event.rs` tests and the phone's `GameEventSigner`), which is a protocol
   change with its own review — not a configuration toggle.

Until that decision is taken and recorded, chess is activated for what both clients already send: a solo win of any
mode, and a Classic or Random PvP win.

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
