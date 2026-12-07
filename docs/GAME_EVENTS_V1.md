# UltraNet game events — a signed resignation, an agreed draw and a reported result (v1)

**Status:** implemented in `src/games/event.rs` (encoding and verification), `src/games/service.rs`
(`submit_signed_event`), `src/games/store.rs` (schema 14, `signed_events`) and the HTTP route
`POST /api/games/events`. The client half is `android-app/.../wallet/GameEventSigner.kt`.
**Date:** 2026-11-30.

This is the companion to `ULTRACHESS_REFEREE_SPEC_V1.md`. The referee judges a *position*; an event
records *who said the position is over*. Neither is payment authority: chess stays `record_only`.

---

## 1. Why the event is not verified inside the referee

The referee is a WebAssembly adapter with a 4,096-byte payload and a 5,000,000-unit fuel budget. A
Dilithium5 public key is 2,592 bytes and a signature 4,627. A draw — two keys, two signatures — is
**about 14,438 bytes**, three and a half times the whole adapter input, before any of the event fields.
Even a resignation is 7,256 bytes of key and signature. And verifying one Dilithium5 signature inside a
5,000,000-unit run would exhaust the budget long before the board was replayed.

So the referee cannot be handed the material. **This is a size limit, not a policy choice, and the
protocol does not pretend otherwise.**

### The proposal that follows from it — and what was implemented

The smallest change that keeps the board verdict deterministic *and* makes the event unforgeable:

1. **The `result/v1` payload is unchanged.** No field was added, no field changed meaning, the adapter ABI
   is untouched, and the referee keeps deciding the board exactly as it did.
2. **The event is a separate signed artefact**, verified by the service with the *same* primitive every
   other UltraNet proof uses (`QuantumKeyPair::verify` — Dilithium5), over the *same* kind of canonical
   digest. Nothing new is trusted: no new signature scheme, no new key format, no server-held key.
3. **The event is bound to the payload by a commitment the service recomputes**, so a signature cannot be
   lifted onto a different move list.
4. **The evidence is stored verbatim** — payload, commitment, both public keys, both signatures — so any
   third party can re-verify it without asking this service. The service never *manufactures* an event: it
   cannot, because manufacturing one needs a player's private key.

The residual trust is stated plainly: the service asserts "I checked these signatures", and a reader who
disagrees can check them again from the stored bytes. What the service cannot do is invent one.

## 1a. The match an event belongs to

An event proves *who said the game is over*. It does not prove the game exists: the match id, both addresses
and the chain are fields the client chooses. So a match must be **declared by its players** before any event
is accepted for it (`src/games/matches.rs`, `POST /api/games/matches`).

```text
digest = SHA3-256(
  "UltraNet/game-match/v1"
    || u32le(len) || game_id
    || u32le(chain_id)
    || u32le(len) || match_id
    || u32le(len) || white
    || u32le(len) || black
    || u32le(len) || nonce
    || u64le(timestamp))
```

Three states, one direction: `pending` → `active` → `settled`.

* **Two wallets**: the creator signs (`action: "create"`) and the row is `pending`; the opponent signs the
  same participants (`action: "join"`) and it becomes `active`. A stranger cannot declare a match between two
  other wallets, and an opponent who has not signed cannot be beaten, because the match is not open.
* **A machine**: one side is `matches::NO_WALLET` (sixty-four zeros). No key hashes to that address, so there
  is no second consent to wait for and the match is `active` on the first signature. That is how a game
  against a local computer is declared without inventing a wallet for it.
* **Settling**: the event write moves `active` → `settled` **in the same transaction** that stores the event.
  A write with no `active` match to settle rolls back, so "one match, one result" is a constraint rather than
  a convention.

The service refuses an event whose `chain_id`, `white` or `black` differ from the registration: a player
cannot choose its opponent after the fact. The chain a game plays on is the game's own, not the request's.

## 2. The canonical message

Both players, and the service, must build identical bytes. SHA3-256 over:

```text
"UltraNet/game-event/v1"
  || u32le(len) || kind          "resign" | "draw_agreed" | "result"
  || u32le(len) || game_id       the registry game id: 32 lowercase hex characters
  || u32le(chain_id)             3 for Ultra Chess
  || u32le(len) || match_id      16..64 of [a-z0-9_-] — this match, not the game
  || state_commitment            32 raw bytes (§3)
  || u32le(len) || white         the white player's address, 64 lowercase hex
  || u32le(len) || black         the black player's address, 64 lowercase hex
  || u8(side)                    "resign" and "result": 0 white, 1 black — absent for a draw
  || u32le(len) || nonce         16..64 lowercase hex characters
  || u64le(timestamp)            seconds since the epoch
```

All integers little-endian, every variable-length field length-prefixed, no optional field, no JSON —
the same rules `verifier.rs` states for its own domain. The wallet signs this **32-byte digest**, which
is what every UltraNet signature signs (`DetachedSignature` over the digest, verified by
`QuantumKeyPair::verify(public_key, digest, signature)`).

Two properties are deliberate:

* **The draw message names both players and carries no signer.** Both players sign *the same bytes*; each
  signature is then checked against one of the two names. A message that named its own signer would be a
  different message for each of them.
* **The resignation message names the side, not the signer.** The side is what the game needs; the signer
  is established by cryptography, because the signature must verify against the address the message names
  for the resigning side. A client cannot resign on its opponent's behalf: it has no key for that address.
* **A result names the side that reports it and says nothing about the outcome.** The board decides whether
  the game was won, lost or drawn (§4a); an event that also carried an outcome would be a second, weaker
  claim about the same fact. The `side` byte is there for the same reason it is on a resignation: the
  reporter is inside the bytes, so a signature cannot be moved from one participant to the other.

A side may be the **zero address**, meaning *no wallet on that side* — a computer opponent. No key hashes
to it, so a resignation naming it as the *resigning* side can never be signed, and a draw naming it can
never collect two signatures. The rule enforces itself.

## 3. The state commitment

```text
state_commitment = SHA3-256(
    "UltraNet/game-state/v1"
  || u32le(len) || game_id
  || u32le(chain_id)
  || u32le(len) || match_id
  || u32le(len) || payload)      the exact result/v1 bytes the referee replays
```

The client sends its commitment; the service **recomputes it from the payload it received** and refuses
the event unless the two are equal. A signature over a commitment to one position therefore cannot be
used with another position.

## 3a. The payload must agree with the event

The commitment binds the event to the payload bytes. The payload's own header is checked as well: its
`version` must be 1, its game byte must be Ultra Chess's (2), its `chain_id` must be the event's, and — for a
resignation or a result — its `player_side` must be the side the event names. Without the last rule a
resignation could be attached to a position in which the *opponent* is to move, which is not a resignation of
anything, and a result could be attached to a game its reporter did not play.

## 4. Verification, and what the answer means

`event::verify(fields, proofs, now)` — pure, clock injected:

| Event | Signatures | Rule | Outcome |
|---|---|---|---|
| `resign` | exactly 1 | it must verify against the address named for the resigning side, which must not be the opponent | that side loses: `white_wins` / `black_wins` |
| `draw_agreed` | exactly 2 | one must verify against each named player, and the two must be different addresses | `draw` |
| `result` | exactly 1 | it must verify against the address named for the reporting side | none — the board decides (§4a) |

Every refusal is the same shape of answer — which rule failed, never which byte. A proof carries **no
address field**: the address is derived from the public key (`hex(SHA3-256(pk))`), so a client cannot
claim to be a player it holds no key for.

For a resignation or an agreement the service then asks one more question of the shipped referee: **is the
position still undecided?** Only `cancelled` (unfinished) may be resigned or agreed drawn. A mate on the
board is refused (`board_already_decided`) before anything is written, so an agreement cannot overrule
checkmate and a resignation cannot replace a result the board already has.

## 4a. A result, and what it becomes

A `result` asks the referee the opposite question: the position must be **decided**, and its verdict — read
from the reporting side — is the outcome. An unfinished board is refused with `board_undecided`. The payload
must carry the same `player_side` as the event, because the reporter is whose report it is.

The event becomes more than a receipt. In one transaction the service stores the event, settles the match and
writes the `wins` row the result earned:

* the row belongs to the side the board decided for, and to the reporter on a draw, which is nobody's win;
* `wins.match_id` and `wins.chain_id` name the match and the AppChain, and `UNIQUE (game, chain_id, match_id)`
  makes one result per match a fact about the database, not a convention;
* `wins.id` **is** the evidence id, so the verification binding is written against the row that was just
  committed — a binding can never name a result that does not exist.

Whether that result is `verified` and pays is the registry's answer, not the report's: the row is written
`verified` only when an **approved** verifier exists for chess on this chain and its module hash is the
referee this service ran, in which case the transcript (input, output, fuel) is recorded through
`record_verification`. With no approved verifier the receipt is still written, says `verified: false`, and
pays nothing — the policy's `pays` flag is switched off for that one call rather than a second reward
formula being invented. No `evidence` row and no `verification_ref` are written in that case: the binding
records which module judged the result, and nothing did. The two paths are otherwise the same transaction —
event, match, receipt — so `verified: false` means "nobody judged this", not "a judgement failed"; the latter
leaves no row either, but not by one mechanism: an adjudication refusal (`board_undecided`, `invalid`) is
returned by the referee **before** the write transaction is opened, so there is nothing to roll back, while a
failure inside that transaction — the verification binding, the lifecycle row, the credit — rolls the whole
transaction back. Either way nothing is recorded and the digest is not spent. Rows written before schema 22 keep
`match_id` and `chain_id` NULL; nothing is backfilled.

## 5. Replay protection

Three locks, cheapest first:

1. **Window** — `|timestamp − now| ≤ 300 s`, the same window every signed proof on this service uses.
2. **Digest uniqueness** — `signed_events.digest` is `UNIQUE`, so the same event cannot be recorded twice.
3. **Match uniqueness** — `UNIQUE (game, match_id)`, so a *different* event for a match that already has
   one is refused too. A resignation re-signed with a fresh nonce is still one resignation.

A repeat is answered `event_already_recorded`, asked *before* the lifecycle, because that is the reason that
is actually true — the match having settled is the consequence, not the cause.

The answer to a recorded event says what it established, so a client does not infer it from a 200:
`authenticated` (signatures verified, registered match, open state), `board` (`undecided` for a resignation
or an agreement; `win`, `loss` or `draw` for a result, read from the reporting side), `verified` (true only
for a result an approved verifier judged), and — for a result — `evidence_id`, the `wins` row it became, and
`reward_units`, what it credited.

## 6. THE HTTP route

`POST /api/games/events` — generic, not chess-specific: it names a `game_id` and the service refuses a
game for which it ships no referee. The body is 48 KiB-capped *at this route only* (a draw is ~20 KB of
keys and signatures plus up to 8 KB of payload, hex), the same arrangement the verifier submission uses.

```json
{ "game_id": "530bc94d…", "chain_id": 3, "match_id": "…", "kind": "resign", "side": 1,
  "payload": "…hex…", "state_commitment": "…hex…", "white": "…", "black": "…",
  "nonce": "…", "timestamp": 1800000000,
  "proofs": [ { "public_key": "…hex…", "signature": "…hex…" } ] }
```

No session token: the signatures are the authentication, and a session would only add a second way to be
wrong about who is asking.

## 7. What this does not do

A resignation or an agreement still pays nothing and marks nothing `verified`: those two kinds authenticate
*who said so*. A result pays only when an approved verifier judged it (§4a), and with the shipped default —
chess record-only — even a judged result is recorded and anchored rather than paid. Nothing here anchors an
event by itself; the `wins`/roots path is unchanged.

## 8. What a client does

`ChessResignationFlow` (Android) is the reference implementation: describe the position as `result/v1`
(`ChessPayload`), declare the match once per game (`match_id` is the game's own id), sign the event over the
commitment, submit it, and show a result **only** when the answer says `authenticated`. The seed never leaves
`WalletController`; it is handed the canonical preimage and returns a proof. A locked wallet sends nothing.
