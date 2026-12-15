# Random Start — Owner Decision

Date: 2026-12-14
Game: UltraChess
Chain ID: 3
Registry game id: `530bc94d06453de7d659cf0c5ca53487` (`src/games/identity.rs:68`)
Catalog game id: **none** — Ultra Chess is a built-in game and has no `platform_games` row
(`src/games/identity.rs:12`, `P3-VERIFIER-APPROVAL-REQUEST.md:186`)

This document records a direction. It authorises no implementation, submission, approval, merge or
deployment (§8).

## 1. Decision

UltraChess Random mode should use a **server-generated and server-authoritative starting position**.

The client must not choose or authoritatively supply the Random starting FEN. The server generates a valid
Random starting position, persists it, and supplies it to the Android or web client. The submitted result must be
checked against that persisted position before the existing WASM referee evaluates the move replay.

## 2. Starting-position rules

The generated position must satisfy the existing Random rules:

- Exactly one king per side.
- Sixteen pieces per side at the initial position.
- Eight pawns per side.
- Bishops on opposite-coloured squares.
- Valid shuffled back ranks.
- No castling rights.
- Valid initial FEN.

The server-generated position is authoritative. Client-side validation remains useful for gameplay but is not a
security boundary.

The generator these rules describe already exists on the client: `ChessPosition.random()` shuffles each back rank
until the two bishops sit on opposite-coloured files and clears castling rights
(`android-app/.../ui/chess/ChessRules.kt:149-181`). Moving it behind the API does not change the rules; it changes
who is trusted to apply them.

## 3. Persistence and identity

The initial implementation should use a server-side persisted position. The persistence record must be associated
with:

- Game ID.
- Normalized wallet address.
- UTC game day.
- A unique game/session identity, if multiple Random games per wallet per day are permitted.
- The authoritative FEN.
- Creation and consumption status.

The current `result/v1` format has no explicit game/session identifier
(`adapters/chess-referee/src/referee.rs:199-250`: version, game, chain, day, side, flags, claimed, move count, FEN,
move triples — and nothing else). Therefore, the first implementation must not assume that a client-supplied FEN
can be matched to a unique session without an additional server-side identity mechanism.

## 4. Session policy — unresolved owner decision

Two policies are technically possible:

**Option A — one Random game per wallet per UTC day.** Use `(game_id, normalized_address, day)` as the server-side
key. This is the smallest implementation and does not require a new payload field.

**Option B — multiple Random games per wallet per UTC day.** Introduce a server-issued session/game identifier and
bind every submitted result to it. This requires an explicit protocol or authenticated-envelope design.

No policy is selected by this document. The owner must decide before implementation.

## 5. Result validation

Before invoking the existing referee:

1. Authenticate the wallet.
2. Resolve the applicable server-side Random game/session.
3. Load its persisted starting FEN.
4. Reject a submitted FEN that differs from the authoritative FEN.
5. Ensure the session has not already been consumed by an accepted result.
6. Pass the validated replay to the existing WASM referee.

The consume operation and accepted-result persistence must be atomic. A uniqueness constraint must prevent
concurrent duplicate acceptance. The existing `wins(game, address, day, item)` uniqueness rule is not a substitute
for a per-session result constraint.

## 6. Compatibility and scope

- Keep `result/v1` unchanged for the initial server-authoritative FEN design.
- Do not rebuild or modify the existing WASM referee for this change.
- Do not change Classic mode.
- Do not implement Anti-Chess as part of this decision.
- Do not enable ULTRA payments or rewards.
- Do not change production configuration as part of this decision.
- Commitment/reveal for independently provable Random generation fairness is deferred.

## 7. Relationship to PR #48

PR #48 adds a Random FEN-start test vector. It documents that the referee can replay a legal client-supplied FEN.
It does not establish Random-generation authenticity. This decision is a separate follow-up and does not block the
scope of PR #48.

## 8. Approval status

This document records the proposed owner direction: server-generated, persisted, authoritative Random FEN. The
daily-session policy remains unresolved. No implementation, merge, verifier submission, approval, or deployment is
authorized by this document alone.

## 9. Verified facts this decision rests on (2026-12-14)

Recorded separately from the decision, so a later reader can tell which parts are direction and which are measured.
Every line below was checked in this working tree, not taken from a report.

| Fact | Where |
|---|---|
| `result/v1` carries no game, round or session identifier | `adapters/chess-referee/src/referee.rs:199-250` |
| A FEN never travels as a JSON field; it exists only inside the hex payload | `src/games/service.rs:420-435` (request has no `fen` key, `deny_unknown_fields`), `referee.rs:232-243` |
| The service reads only a 15-byte header — version, game, chain, side — and does **not** read day, flags, claimed, FEN or moves on `/chess/results` | `src/games/service.rs:945-970`, used at `:2683` |
| `POST /api/games/chess/results` accepts a result with **no payload at all**; such a win is recorded `verified: false` with no board check | `src/games/service.rs:2677`, `:2734-2735`; route `src/games/api.rs:571` |
| The day used for policy and rewards is the server's own `today()`, not a value the client supplies | `src/games/service.rs:2718`, `:1060-1062` |
| `wins` is unique on `(game, address, day, item)` | `src/games/store.rs:1935` |
| Chess is additionally unique on `(game, item)`, so **the same client `game_id` cannot be accepted twice** — but a fresh UUID is accepted, and that is the gap a per-day/per-session rule closes | `src/games/store.rs:1937`, lookup `:616-622`, conflict `:633-645` |
| No per-round identifier exists server-side; `game_id` and `match_id` are client-generated UUIDs | `android-app/.../ui/chess/ChessScreen.kt:374`, `.../ChessResignation.kt:181` |
| The win, its reward and its evidence are written in one `IMMEDIATE` transaction | `src/games/store.rs:538-553` |
| No start-position route exists on the server or in the client | `src/games/api.rs:482-579`; `android-app/.../data/GamesApi.kt` (no such call) |

### Identifier note

The brief that requested this document named a *Catalog Game ID* of `3ad5f0381149fa50cf608fa87c4e5b48`. A
repository-wide search finds no occurrence of that value, and Ultra Chess has no catalog listing to carry one. The
identifier is therefore **not** recorded above as adopted: the registry game id is `530bc94d…`, chain #3, and if a
catalog row is later created for Ultra Chess its id will have to be taken from that row rather than from this
document.
