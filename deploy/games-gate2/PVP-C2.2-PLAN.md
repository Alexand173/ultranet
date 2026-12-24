# C2.2 — the stake agreement, section in the match card

Status: `PvpStakeFlow` implemented and tested (commit `2c78157`). UI and the two-emulator E2E are not started.
Written 2026-12-24. Nothing here touches the referee, the pool accounting, production, or the payout flags.

## 1. What is being added, and what it is not

The lobby ends when both wallets are bound. A match is playable only when **both sides have staked**, and a stake
is a transfer the payer signed in advance, so this step is two separate signatures by two separate phones. The
service is the only thing that may say both are in.

Not in this step: cancelling or expiring a pending match (finding 7, an owner decision), the playable board itself,
and any change to how a result is settled.

## 2. The section, as a state machine

`MatchCard` already prints `Both wallets bound`, the participants, and one stake line per side. The stake section
replaces those two lines with a block that has an action.

```
                    state                     what the card shows                         the action
  ┌──────────────────────────────────────┬───────────────────────────────────────┬──────────────────────────┐
  │ active, my side not staked           │ "Your stake is not up yet"            │ [ Sign the stake ]       │
  │                                      │ 100 base units = 0.000100 ULTRA       │                          │
  │                                      │ You pay <opponent, grouped> if you    │                          │
  │                                      │ lose.                                 │                          │
  ├──────────────────────────────────────┼───────────────────────────────────────┼──────────────────────────┤
  │ active, my side held                 │ "Your stake is held"  (green dot)     │ none                     │
  │                                      │ + "Waiting for <opponent> to stake."  │                          │
  ├──────────────────────────────────────┼───────────────────────────────────────┼──────────────────────────┤
  │ active, both held                    │ "Both stakes held"                    │ [ Start the game ]       │
  │                                      │                                       │ enabled                  │
  ├──────────────────────────────────────┼───────────────────────────────────────┼──────────────────────────┤
  │ signing in flight                    │ "Signing…"                            │ button disabled          │
  ├──────────────────────────────────────┼───────────────────────────────────────┼──────────────────────────┤
  │ refused / unavailable / locked       │ the message, beside the button        │ [ Try again ]            │
  └──────────────────────────────────────┴───────────────────────────────────────┴──────────────────────────┘
```

Rules the section must keep:

* **No agreement before the service says so.** `Held` on this side is not "agreed". The green state is
  `report.bothStakesHeld`, and only that state enables `Start the game`. A stake that failed leaves the card in
  "waiting", never in "agreed".
* **The amount and the direction, in words.** `100 base units = 0.000100 ULTRA`, and "you pay X if you lose",
  with X grouped eight characters at a time like the address. The payee is never implied.
* **One action per side.** The button stakes only the wallet signed into this phone; a player cannot stake for the
  other side, and the UI must not suggest it can.
* **Retry is the same bytes.** `PvpStakeFlow` holds the payload; the UI's retry is a second call to `stake()`, not
  a second signature. The button label stays `Try again`, never "Sign again".
* **The poll keeps the truth.** `status()` every 3 s while the card is open, replacing the report — the same
  pattern the lobby uses, and it stops on `settled`.

Polling during a stake in flight is paused; a read that lands mid-sign would show the old state and read as a bug.

## 3. Wiring in `PvpLobbyScreen`

| flow dependency | binding in the screen |
| --- | --- |
| `address` | `controller.state.storedWallet?.address` |
| `read` | `gamesApi.registeredMatch(CHESS_REGISTRY_ID, code)` |
| `terms(payer)` | `controller.accountSnapshot()` for the nonce, `controller.estimate(...)` for fee/gas → `PvpStakeTerms`; `null` when either does not answer |
| `sign` | `controller.signMatchStake(request)` |
| `declare` | `gamesApi.declareStake(CHESS_REGISTRY_ID, code, body)` |

`terms` is the only new plumbing, and it must read the node: a transfer signed over a stale nonce is refused by
the node, and the flow cannot invent one. Where the controller exposes no single call for it, add
`WalletController.stakeTerms()` returning `PvpStakeTerms?` and give it a JVM test with a stubbed `WalletApi` — the
conversion (base units, gas) is what a test can pin without the native library.

## 4. Decisions this needs before the UI is coded

1. **A payload does not survive the process.** `pending` lives in memory, so a phone that is killed between
   "signed" and "answered" signs again on the next attempt — a second authority over the same wallet for the same
   match. Options: persist the payload beside the match (needs a store decision), or accept it and let the service
   answer `stake_already_held` (which the flow already treats as `Waiting`). **Recommendation:** accept, document,
   because the service's one-stake-per-match rule is the guard, and the retry after a restart is a fresh
   authorisation by a player who is watching.
2. **Envelope lifetime vs the device clock.** The deadline is device time; the node lags ~20 s (see
   `node-clock-skew-rejects-transactions`). One hour of lifetime is far more than the skew, so no change is
   needed — but the flow's `bad_terms` path is what catches a badly wrong phone clock, and it should be seen in
   the E2E once, deliberately.
3. **What "start" means.** Nothing starts a game yet. The `Start the game` button should be present but wired to the
   playable board in a later step; until then it stays disabled or is left out, and the card says both stakes are
   held. **Do not** ship a button that does nothing.

## 5. Tests

**Already green (JVM, commit `2c78157`):** 16 in `PvpStakeFlowTest`, plus `PvpLobbyFlowTest` 9 and `MatchStakeTest`
6 — 31, no failures. Covers: terms signed, payee direction from both colours, one signature across a retry,
re-sign after a refusal, locked wallet, node silence, non-active match, machine opponent, stranger, already-held,
`held` not assumed from a 200, body field names.

**Instrumented, one emulator (new):**
* `PvpStakeFlowHomeTest`: real `WalletController.signMatchStake` against the local service — stake a match the
  phone declared, read `held` back, then a second `stake()` sends **no** new signature (assert one declaration on
  the service).
* expired envelope: a payload whose deadline has passed is refused by the service, and the card stays in waiting.

**Two emulators, end to end (the acceptance gate):**

```
  emulator A (5554)                  service (127.0.0.1:8095)              emulator B (5556, -read-only)
  ─────────────────                  ───────────────────────               ────────────────────────────
  wallet A: declare  ──────────────► pending            ◄──────────────  wallet B enters code, joins
                                                            active
  wallet A: stake    ──────────────► white held
  wallet B: stake    ──────────────► black held
                                          both held
  both: card reads "Both stakes held" and only then is Start enabled
```

Steps, each asserted by reading the service rather than the screen:

1. `GET /matches/chess/<code>` after A's stake: `white=held`, `black=none`, `bothStakesHeld=false`.
2. After B's stake: both `held`, and **both** devices show the agreed state (the UI rule).
3. Kill B mid-signature (before its POST lands); restart; B stakes again → the service holds exactly one stake for
   B, and the card still agrees.
4. A negative: only A stakes, then the E2E checks that nothing on either device offers to start a game.

Two emulators of the same AVD need `-read-only` and distinct ports; the test script currently assumes one serial.
That change belongs with the E2E, not with the UI.

## 6. Order of work

1. `WalletController.stakeTerms()` + JVM test (no native).
2. `PvpStakeFlow` wiring in `PvpLobbyScreen` + instrumented `PvpStakeFlowHomeTest` on one emulator.
3. The two-emulator E2E script and the negative case.
4. Runbook note in `PVP-STAKE-VERIFICATION.md`, then ask for a gate decision.

Definition of done: both stakes `held` is the only state that enables a game; a failed or missing stake leaves the
match blocked with a readable reason; a retry never produces a second signature; and the two-emulator run shows
both devices agreeing only after the service does.
