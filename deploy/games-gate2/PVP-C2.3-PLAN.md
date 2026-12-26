# C2.3 — the board and the start of a PvP game

Status: planned, nothing implemented. Written 2026-12-24, after C2.2 went green on two devices.
Scope note: this plan does **not** touch the referee's rules, the pool accounting, production, or the payout flags.
It adds one state transition and one transport, and it reuses the referee that already validates replays.

## 1. What exists, and what is genuinely missing

```
  wallet A ── declare ──┐
                        ├─▶ matches (pending) ── join ──▶ active ── stake ──▶ active + both stakes held
  wallet B ── join ─────┘                                                          │
                                                                                   │  ??? ← nothing here
                                                                                   ▼
                                                        signed result/v1|v2 ──▶ settled ──▶ payout worker
```

Everything up to "both stakes held" is real and proven: schema 27, the declaration and join, the stake hold, the
payout worker, and a two-device E2E that ends with the service reporting both stakes held.

What is missing is the middle: a match has **no `playing` state**, there is **no way to send a move**, and the
Android board has no mode in which the opponent is a person. A result can only be submitted as a whole signed
replay, which is fine at the end of a game and useless during one.

## 2. The one design decision that shapes everything

A live game needs the other side's moves. Two ways:

| option | what it costs | what it buys |
| --- | --- | --- |
| **A. Service-mediated transcript** — each move is a small signed record appended to the match; the board reads the transcript | one route, one table, one signature per move, a poll | live play, resumable games, a transcript the result must match, and something to time out on |
| **B. Play-out, submit at the end** — devices exchange moves out of band, the result is the replay | nothing new on the server | nothing during the game: no turn order, no resume, no way to notice a player who vanished |

**Decided 2026-12-24: A, with the referee validating on read.** The transcript is stored as each move arrives;
legality is proved by replaying the whole transcript, and a transcript that does not verify never produces a state
a client may act on. The condition attached to that decision is the important half of it:

* a read that cannot verify the transcript answers *unverified*, with no `state`, no `turn` and no last ply — never
  a best guess;
* the referee replay-confirms the entire transcript before the state is used for a result or for settlement;
* an invalid transcript can never authorise a payout. The settlement path already replays through
  `chess::verify`, and C2.3 adds the binding: the result must name the transcript digest it was played on.

Consequence for cost, which the original wording of this section understated: a read is a full replay, and the board
polls. The verdict is therefore cached by `(match, ply_count, transcript_digest)`, and the measured cost of one
200-ply replay is recorded before this ships.

## 3. Server work

### 3.1 The `playing` state

`MatchState` gains `playing` between `active` and `settled`. It is entered **only** by
`POST /api/games/matches/{game}/{match}/start`, which:

* requires both stakes `held` (`stakes.white == "held" && stakes.black == "held"`) — no other route to `playing`;
* is signed by one player (the same one-signature discipline as a declaration; the other has already consented by
  staking), idempotent, and answers the match as it stands;
* records `started_at` and `started_by`, so a reconnected phone learns the truth from the service;
* refuses `start` on a match that is `settled` or already past `playing` (idempotent answer, not an error).

Schema 28: `matches.started_at INTEGER`, `matches.started_by TEXT`, and `playing` added to the state check.
Migration 27 → 28 is additive; a rehearsal against a copy of the production database, like the 22 → 25 one.

### 3.2 The transcript

Schema 28 also adds `match_moves(match_id, ply, by_address, move, signature, received_at)` with `(match_id, ply)`
primary key, so a duplicate ply is a no-op and two different moves for one ply is a refusal.

Routes:

* `POST /api/games/matches/{game}/{match}/move` — body `{ply, move, nonce, timestamp, proof}`; the move is UCI
  (`e2e4`, `e7e8q`); refused unless the match is `playing`, the signer is the player whose turn it is, and the ply
  is the next one;
* `GET /api/games/matches/{game}/{match}/moves?from=N` — public, like the match itself.

Turn order and legality are checked by replaying the transcript through the referee, and the answer carries
`state`, `turn` (white/black), and the last ply — the board's only source of truth about whose move it is.

### 3.3 How the staked money is settled

Unchanged: the existing signed `result/v1|v2` event with the full replay, verified by the referee, then the payout
worker. C2.3 adds one rule: **a submitted result must match the transcript**, or the transcript wins and the result
is refused. That is a `matches.rs` check, not a new mechanism.

## 4. Client work (Android)

The board already exists and is tested (`ChessScreen`, `ChessRules`, the accessibility-complete board). PvP reuses
it in a fourth mode, and the differences are exactly four:

1. **the opponent is the transcript**, not the local engine: no `ChessAi`, no thinking state;
2. **moves are sent**, and the board is only enabled when `turn == my colour` and the match is `playing`;
3. **a `Start the game` button**, which is what C2.2 deliberately left out — enabled only when the service answers
   `playing`, never by a local flag;
4. **resignation is a signed event** (already implemented), and the result is the existing signed replay.

Polling: the transcript route every 2 s while it is my opponent's turn, and every 10 s otherwise. A move is sent
with a fresh signature over `(match, ply, move)` — the same discipline as a declaration, no session.

## 5. Tests

* **Rust, `games::`**: `start` refuses a match with one stake, twice, and after `settled`; `playing` is not reachable
  any other way; a move out of turn, a move for a ply that exists, an illegal move by replay, a move by a stranger,
  and a move on a non-`playing` match are each refused with their own code; a result that disagrees with the
  transcript is refused. Schema 28 rehearsal on a copy of production.
* **Android, JVM**: the PvP board's turn gate (my move / their move), and that no move is sent when the service says
  it is not my turn. **Instrumented, one device**: transcript read, a move posted, the board following it.
* **Two devices, end to end** — the gate for C2.3: the existing `run-pvp-stake-e2e.sh` extended past both stakes
  held: A starts, the service answers `playing`, both boards enable on their own turn, a short game (four plies
  each) is played through the transcript, A resigns, the service settles, and `pool-audit` reports the charge.

## 6. Decisions, as taken on 2026-12-24

1. **Move transport: A**, the service-mediated transcript.
2. **Referee timing: on read**, with the three conditions in §2 — an unverified transcript has no state, settlement
   replays the whole thing, and no payout from a transcript the referee has not confirmed.
3. **What happens when a player stops moving**: C2.3 recommends *nothing* — a stalled match stays `playing` and the
   money stays staked, because any timeout is a rule about who wins and that is an owner decision, not a UI one. A
   `pool-audit` line for matches `playing` longer than a day would show the size of the problem.
4. **Time control**: none in C2.3. A clock is a per-move rule the referee would have to enforce; it belongs with the
   timeout decision above.

## 7. Order of work

1. ~~Schema 28 + `start` + tests~~ — **done, `5b77ad6`**: `playing` in the state ladder, `started_at`/`started_by`,
   `POST /matches/{game}/{match}/start` signed over `UltraNet/game-start/v1`, both stakes held as a condition of the
   write rather than a check before it, a 27 → 28 rehearsal that keeps every row, and the settle path widened so a
   machine match (which never stakes) still settles from `active`.
2. ~~Move route + transcript + turn/legality by replay + tests~~ — **done**: `POST /matches/{game}/{match}/move`
   appends a signed ply (schema 29, one ply one move), `GET /matches/{game}/{match}/moves` answers `verified: true`
   with `turn`/`outcome`/`transcript_digest` only when the referee has replayed the whole transcript, and
   `verified: false` with a reason otherwise. See §8 for the measured price of that read.
3. ~~Android board in PvP mode, reading the transcript, sending signed moves~~ — **done**: `ChessUci` (the only
   conversion between two square numberings), `PvpBoardFlow`, `PvpBoardScreen`, and the shared `ChessBoard`. The board
   accepts a tap only when the service says it is this wallet's move and the transcript is verified; an unverified
   transcript freezes it with the reason. Not done in this step: the one-device instrumented test, and reporting a
   finished game as a result (resignation already settles through the existing event path).
4. ~~`Start the game` on the C2.2 card, enabled only on `playing`~~ — **done**: the button appears while the match is
   `active` and both stakes are held, and becomes `Open the board` once the service answers `playing`. The lobby learned
   the state it had never seen: `playing` is bound, keeps its stake card, and reads "Game in progress".
5. Two-device E2E extended to a played game and a settled result.
6. Runbook update, then the gate decision.

Definition of done: a `playing` state that only both stakes can reach; two devices playing each other through the
service with the referee refusing any illegal transcript; a result that must agree with the transcript; and the
money moving exactly once, on the existing payout path.

## 8. What one read costs, measured

The service owns no native referee — `src/chess` is compiled for tests and for a build that asks for it — so a read
compiles the shipped `chess-referee` module and runs it over the whole transcript. That is the price of validating on
read, so it was measured before anything was cached:

```
MEASURED one 200-ply transcript read: 146.404645 ms     (cargo test --lib, debug profile, workstation)
```

146 ms of server CPU per read, on a debug build. The board polls every 2 s while it is the opponent's turn, so one
match in view costs about 7% of a core continuously, and the cost is linear in plies *and* paid again identically for
a transcript that has not changed.

That is what the verdict cache is for: keyed by `(match, ply_count, transcript_digest)`, so a poll that changes
nothing costs a hash lookup and a move costs one replay. It is deliberately **not** in this step — the number came
first, exactly as the decision asked.
