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
  │ active, both held                    │ "Both stakes confirmed"               │ none — C2.3              │
  │                                      │ "Ready to play"; financially ready,    │                          │
  │                                      │ board not in this build                │                          │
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
| `terms(payer, payee)` | `controller.stakeTerms(payee)` → `PvpStakeTerms` (node nonce, node fee/gas, node clock); `null` when the node does not answer or sends no clock |
| `sign` | `controller.signMatchStake(request)` |
| `declare` | `gamesApi.declareStake(CHESS_REGISTRY_ID, code, body)` |

`stakeTerms()` is implemented (commit below) and the conversion it does — snapshot + fee estimate + server clock →
terms — is a pure function with its own JVM tests (`stakeTermsOf`), because the controller itself needs Android.

## 4. Decisions (answered by the owner, 2026-12-24)

1. **A payload does not survive the process.** Accepted: a signature may be repeated after the app is killed.
   `stake_already_held` leads to a re-read, and the UI shows the server-confirmed `held` with no new signature; if
   the service holds no stake, a new payload is allowed provided the terms and the deadline still hold. A retry
   while the process is alive must send identical bytes. No local persistence of the signature or the envelope in
   C2.2.
2. **The envelope deadline and the device clock: the server is the authority.** `expires_at` and the transfer's
   `timestamp` come from the server's terms, never from the phone. The phone's own check only names an obviously
   dead term and is not proof of validity. On `bad_terms` the payload is dropped, a readable message is shown, and
   the player is never asked to unlock the wallet. The two-emulator E2E must include a deliberately skewed device
   clock.
3. **"Start the game" waits for C2.3.** C2.2 ships no enabled Start. With both stakes `held` the card says
   `Both stakes confirmed`, `Ready to play`, and that the match is financially ready while the board is not
   available yet. In C2.3 the button becomes active only on a server-confirmed transition into a playable state,
   never by changing the screen locally.

Implemented for (2): the terms carry `serverNowSeconds`, read from the node's `Date` header by
`WalletController.stakeTerms()`; a node that sends no clock yields no terms at all rather than a phone-timed guess.
`expires_at` and the transfer timestamp are built from it, and `bad_terms` is the path that catches a wrong clock.
Covered by `StakeTermsTest` and `PvpStakeFlowTest`.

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
