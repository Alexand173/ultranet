# Ultra Chess — `result/v1` payload and referee, specified

**Status:** the format and the referee in `adapters/chess-referee` are implemented and tested. The
module is **not registered, not approved and pays nothing**: chess stays `record_only` until an
operator submits and approves a verifier through the existing registry. Nothing in this document
authorises a payout, and nothing here changes the adapter ABI or any signed verifier field.

The service runs it on a reported win: `POST /api/games/chess/results` carries the payload and
`Service::board_verdict` replays it, refusing a claim the board contradicts. The app sends one for
Classic and Random. **Anti-Chess sends none**, because this format has no variant byte and a referee
reading an anti game would apply the standard rules and refuse a win that really happened — that win
is still reported and recorded, and its receipt says no board proved it.

**Date:** 2026-11-29 · **AppChain:** #3 · **Registry game id:** `530bc94d06453de7d659cf0c5ca53487`

---

## 1. The outer frame is unchanged

The module speaks adapter ABI 1 exactly as `src/games/adapter.rs` defines it:

```text
input  = u8 abi_version (1) || 32-byte player address || u32le payload_len || payload
output = u8 abi_version (1) || u8 outcome || u32le score || 32-byte digest
```

`input_capacity` is 4,200 bytes, so the payload may be at most 4,096. This document specifies the
payload only. No second ABI exists, and a payload this referee does not understand is *refused inside*
ABI 1 rather than signalled by a new export.

## 2. Payload `result/v1`

Little-endian throughout, no padding, no optional trailing bytes.

| Offset | Size | Field | Rule |
|---|---|---|---|
| 0 | 1 | `version` | must be `1` |
| 1 | 1 | `game` | must be `2` (UltraGrid is `1`) |
| 2 | 4 | `chain_id` | u32le, non-zero; carried and committed, not used for adjudication |
| 6 | 4 | `day` | u32le, `0..=3_650_000`; days since 1970-01-01, carried and committed |
| 10 | 1 | `player_side` | `0` white, `1` black — the side the submitting address played |
| 11 | 1 | `flags` | bit0 `FEN_START`, bit1 `DRAW_AGREED`; bits 2–7 must be zero |
| 12 | 1 | `claimed` | `0` unfinished, `1` win, `2` loss, `3` draw — from `player_side`'s view |
| 13 | 2 | `move_count` | u16le, `0..=1300` |
| 15 | 1 | `fen_len` | present only when `FEN_START`: `1..=92` |
| 16 | `fen_len` | `fen` | only when `FEN_START`: ASCII, the FEN rules in §3 |
| — | `3 × move_count` | `moves` | `{u8 from, u8 to, u8 promotion}` each |

When `FEN_START` is clear the moves start at offset 15 and the game begins from the standard position.

### 2.1 Squares and moves

Squares are `a1 = 0, b1 = 1, … h1 = 7, a2 = 8, … h8 = 63` — file-major, white's back rank first.

| `promotion` | meaning |
|---|---|
| 0 | not a promotion |
| 1 | queen |
| 2 | rook |
| 3 | bishop |
| 4 | knight |

* Castling is encoded as the **king's** two-square move: `e1g1` (0→6), `e1c1` (0→2), `e8g8`
  (60→62), `e8c8` (60→58). `promotion` must be 0.
* En passant is encoded as the capturing pawn's diagonal move onto the target square; the captured
  pawn is removed by the referee.
* A move to the last rank with `promotion = 0`, or a promotion code on a move that does not reach it,
  is **illegal** and the request is refused.

### 2.2 Size limits

| Limit | Value | Why |
|---|---|---|
| payload | 4,096 bytes | the ABI's input capacity minus the 37-byte frame |
| moves | 1,300 | 15 + 1 + 92 + 3×1300 = 4,008 ≤ 4,096 with the longest FEN |
| FEN | 92 ASCII bytes | the longest FEN these rules accept |
| halfmove clock (FEN) | 0–150 | beyond 100 the position is already drawn; beyond 150 it cannot arrive legally |
| fullmove number (FEN) | 1–10,000 | bookkeeping only |
| `day` | 0–3,650,000 | keeps the calendar arithmetic finite, as `adapter.rs` does for Grid |

A request larger than any of these is refused; nothing is truncated and no field wraps. The format fits
the existing capacity, so **no capacity change is proposed**.

## 3. Start modes

**Standard start** (`FEN_START` clear) is the position after `rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR
w KQkq - 0 1`, halfmove clock 0.

**FEN start** (`FEN_START` set) accepts a six-field FEN and nothing else:

* exactly six fields separated by single spaces; no leading or trailing space; ASCII only; ≤ 92 bytes;
* **board**: eight ranks separated by `/`, each summing to eight files, pieces `KQRBNPkqrbnp` and
  digits `1`–`8`; exactly one king per side; at most sixteen pieces and at most eight pawns per side;
  no pawn on rank 1 or rank 8;
* **side**: `w` or `b`;
* **castling**: `-`, or one to four of `KQkq` in that order. Each right must be consistent with the
  board — `K` needs the white king on e1 and a white rook on h1, `Q` the king on e1 and rook on a1,
  `k`/`q` likewise on e8/h8/a8;
* **en passant**: `-`, or the target square. It must be on rank 6 when white is to move and rank 3 when
  black is to move, the square and the square the pawn passed through must be empty, and the
  double-pushed pawn must be present on the rank behind it;
* **halfmove** `0..=150`, **fullmove** `1..=10_000`;
* the position must be **legal**: the side *not* to move must not be in check (this also refuses
  adjacent kings).

Anything else is refused as an invalid request. A position is never guessed at or repaired.

## 4. Adjudication

The moves are replayed from the start position. Every move must be legal in the position it is played
in — piece movement, path clearance, captures, castling rights and paths, en passant availability,
promotion — and must not leave the mover's own king in check. **The first illegal or malformed move
refuses the whole request**; nothing is applied speculatively and no partial result is reported.

The result is then read off the final position, in this fixed order. The first rule that matches decides:

| # | Condition | Verdict |
|---|---|---|
| 1 | side to move is in check and has no legal move | **checkmate** — the side to move loses |
| 2 | side to move is not in check and has no legal move | **stalemate** — draw |
| 3 | insufficient material (K v K, K+B v K, K+N v K, K+B v K+B with same-coloured bishops) | draw |
| 4 | the final position has occurred five times | draw (fivefold, automatic under FIDE) |
| 5 | halfmove clock ≥ 150 | draw (seventy-five-move, automatic under FIDE) |
| 6 | the final position has occurred three times | draw (threefold) |
| 7 | halfmove clock ≥ 100 | draw (fifty-move) |
| 8 | `DRAW_AGREED` set | draw (agreement) |
| 9 | none of the above | **unfinished** |

Rules 1–3 precede 8 on purpose: a flag cannot paper over a mate, and a dead position is a draw whatever
anyone agreed.

**Threefold and fifty-move are claims under FIDE, not automatic draws.** This protocol has no claimant,
so the referee treats the claim as made at the final position: repetition is counted against the *final*
position and the fifty-move clock is the *final* position's. A game that passed through a third
repetition and then played on is therefore not a draw — which is what FIDE says when nobody claims. The
seventy-five-move rule is implemented and is unreachable in practice because rule 7 fires first; both
produce a draw, so the ordering changes when the game ends, never what a finished game is worth.

**Repetition** compares a 128-bit Zobrist key of the whole position: piece placement, side to move,
castling rights, and the en passant file when a capturing pawn is present. Two positions with the same
key are treated as the same position.

### 4.1 The claimed result is committed, never trusted

`claimed` is validated for shape only (`0..=3`, and `DRAW_AGREED` requires `3`). It is **never read for
the verdict**: the result comes from the replay. A claim that disagrees with the replay does not change
the outcome and does not refuse the request — refusing would let a mistyped claim destroy a real result,
and honouring it is exactly what this module must not do. The service holds both numbers (the payload's
claim and the verdict) and decides what a disagreement means for rewards; the referee's job is to report
the truth, not to police the claim.

`DRAW_AGREED` is the protocol's representation of a draw by agreement, and it is the only thing that
authorises one: with the bit clear, a claimed draw changes nothing.

## 5. Output

| Outcome | Code | Meaning here |
|---|---|---|
| `invalid` | 0 | the request was refused — malformed payload, unsupported FEN, illegal move (see §6) |
| `win` | 1 | the player's side delivered mate |
| `loss` | 2 | the player's side was mated |
| `tie` | 3 | a draw by any rule in §4 |
| `cancelled` | 4 | the game has not finished — no terminal condition holds |

`score` is the number of plies replayed (equal to `move_count` for a verdict, `0` for a refusal).

**Digest** — a verdict commits to the request and the decision:

```text
sha3_256("UltraChess/result/v1" || input || [outcome] || u32le(score))
```

**Refusal digest** — unchanged from the module's refusing generation, so a refusal means the same thing
across versions:

```text
sha3_256("UltraChess/refused/v1" || input)
```

`input` is the whole ABI input frame, not the payload, so the player, the frame and the payload are all
committed.

## 6. Refusal, determinism, cost

A request is refused (outcome 0) when: the frame is unreadable (negative length, or past the input
region), the payload is shorter than its header or longer than a limit, a field is out of range, the FEN
is unsupported, a move triple matches no pseudo-legal move, or the matched move leaves the mover in
check. A refusal says nothing about who won: it says this request is not a game this referee can read.

The module has no imports, no clock, no randomness and no allocation; the same bytes always produce the
same 38 output bytes and the same fuel. Cost is linear in `move_count`: one single-move legality check per
ply (a step, a ray walk or a pawn test, plus the mover's king), and one full legal-move enumeration at the
end to answer mate or stalemate.

Measured, through the production runner, from the vectors in `src/games/chess_vectors.rs`:

| Vector | Plies | Fuel |
|---|---|---|
| `malformed/trailing-byte` | 0 | 49,391 |
| `fools-mate/white-is-mated` | 4 | 281,032 |
| `repetition/threefold-knight-shuffle` | 8 | 286,414 |
| `long-game/one-hundred-and-twenty-plies` | 120 | **2,211,511** |

So a ply costs roughly 18,400 fuel and the fixed cost of a request is about 50,000. The host's 5,000,000
budget therefore covers a game of roughly 270 plies — comfortably longer than any game played with a
clock, and short of the format's own 1,300-move ceiling. **A request longer than about 270 plies exhausts
its fuel and the host reports `OutOfFuel`, which is a refusal, not a verdict.** That is a real bound and
it is stated rather than hoped for: the format's ceiling is larger than the fuel's, and the smaller of the
two is what an operator should know.

## 7. What this does not do

Resignation and a draw agreed between the players are **not** in this payload: they are authenticated
events, specified in `GAME_EVENTS_V1.md`, because a Dilithium5 key and signature for two players is about
14 KB and this payload is 4,096 bytes. The referee judges the board; the event says who declared it over.


No time control, no clock, no resignation (a resignation is a `claimed` field's business, not the
board's), no draw offers mid-game, no anti-cheat, and no statement that a human played. It answers one
question — *what does this move list make the result* — and nothing else. Chess is `record_only`; see
`docs/GAMES_RULES_AND_PAYOUTS.md` §2.2 for why that stays true until a server-side opponent exists.
