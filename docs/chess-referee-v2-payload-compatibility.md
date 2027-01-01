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
