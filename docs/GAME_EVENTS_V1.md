# UltraNet game events — a signed resignation and an agreed draw (v1)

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

## 2. The canonical message

Both players, and the service, must build identical bytes. SHA3-256 over:

```text
"UltraNet/game-event/v1"
  || u32le(len) || kind          "resign" | "draw_agreed"
  || u32le(len) || game_id       the registry game id: 32 lowercase hex characters
  || u32le(chain_id)             3 for Ultra Chess
  || u32le(len) || match_id      16..64 of [a-z0-9_-] — this match, not the game
  || state_commitment            32 raw bytes (§3)
  || u32le(len) || white         the white player's address, 64 lowercase hex
  || u32le(len) || black         the black player's address, 64 lowercase hex
  || u8(side)                    "resign" only: 0 white, 1 black — absent for a draw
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

## 4. Verification, and what the answer means

`event::verify(fields, proofs, now)` — pure, clock injected:

| Event | Signatures | Rule | Outcome |
|---|---|---|---|
| `resign` | exactly 1 | it must verify against the address named for the resigning side, which must not be the opponent | that side loses: `white_wins` / `black_wins` |
| `draw_agreed` | exactly 2 | one must verify against each named player, and the two must be different addresses | `draw` |

Every refusal is the same shape of answer — which rule failed, never which byte. A proof carries **no
address field**: the address is derived from the public key (`hex(SHA3-256(pk))`), so a client cannot
claim to be a player it holds no key for.

The service then asks one more question of the shipped referee: **is the position still undecided?** Only
`cancelled` (unfinished) may be resigned or agreed drawn. A mate on the board is refused
(`board_already_decided`) before anything is written, so an agreement cannot overrule checkmate and a
resignation cannot replace a result the board already has. This is not an approval of the module: the
result stays `verified: false`, chess pays nothing, and the referee's answer can only ever *refuse*.

## 5. Replay protection

Three locks, cheapest first:

1. **Window** — `|timestamp − now| ≤ 300 s`, the same window every signed proof on this service uses.
2. **Digest uniqueness** — `signed_events.digest` is `UNIQUE`, so the same event cannot be recorded twice.
3. **Match uniqueness** — `UNIQUE (game, match_id)`, so a *different* event for a match that already has
   one is refused too. A resignation re-signed with a fresh nonce is still one resignation.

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

It does not make chess payable, does not mark anything `verified`, and does not anchor the event (the
`wins`/roots path is unchanged). It records an authenticated fact with its evidence, which is what a
future payout gate would need and none of what a payout is.
