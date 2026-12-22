# Ultra Chess — `result/v2` payload and referee, specified

**Status:** specification, agreed before implementation. Nothing here is implemented, registered, approved
or payable. `result/v1` keeps its meaning exactly as `ULTRACHESS_REFEREE_SPEC_V1.md` defines it and keeps
serving Classic and Random.

**Date:** 2026-12-22 · **AppChain:** #3 · **Registry game id:** `530bc94d06453de7d659cf0c5ca53487`

v1 cannot serve Anti-Chess. It has no variant byte, so a referee reading an anti game applies the standard
rules and refuses a win that really happened; that is why the app sends no payload for anti today and the
win is recorded unverified. v2 adds the variant, and with it three rules the variant needs and v1 has no
room for: a king that may be captured, a pawn that may promote to a king, and a stalemate that wins.

A flag bit would have been cheaper and is refused: v1 byte 11 has six spare bits and the referee refuses any
payload with them set, so reusing one would silently change what an existing refusal means. A version byte
is the only extension point that leaves every v1 byte with the meaning it already has.

---

## 1. The outer frame is unchanged

```text
input  = u8 abi_version (1) || 32-byte player address || u32le payload_len || payload
output = u8 abi_version (1) || u8 outcome || u32le score || 32-byte digest
```

`input_capacity` stays 4,200 bytes and no new export appears. A payload this referee cannot read is refused
*inside* ABI 1, as it is today.

## 2. Payload `result/v2`

Little-endian throughout, no padding, no optional trailing bytes.

| Offset | Size | Field | Rule |
|---|---|---|---|
| 0 | 1 | `version` | must be `2` |
| 1 | 1 | `game` | must be `2` (chess) |
| 2 | 4 | `chain_id` | u32le, non-zero; committed, not used for adjudication |
| 6 | 4 | `day` | u32le, `0..=3_650_000`; committed |
| 10 | 1 | `player_side` | `0` white, `1` black |
| 11 | 1 | `variant` | `0` classic, `1` random, `2` anti — the numbering of `chess::Mode::code()` |
| 12 | 1 | `flags` | bit0 `FEN_START`; bits 1–7 must be zero |
| 13 | 1 | `claimed` | `0` unfinished, `1` win, `2` loss, `3` draw |
| 14 | 2 | `move_count` | u16le, `0..=1300` |
| 16 | 1 | `fen_len` | only when `FEN_START`: `1..=92` |
| 17 | `fen_len` | `fen` | only when `FEN_START`: the FEN rules of v1 §3 |
| — | `3 × move_count` | `moves` | `{u8 from, u8 to, u8 promotion}` |

The header is one byte longer than v1's and every field before `variant` keeps its v1 offset, so a reader
that knows v1 can find the first ten bytes of v2 without knowing v2.

### 2.1 `DRAW_AGREED` is gone, and that is the point

v1 let the client set a bit and the referee honoured it. That is a client imposing a result, and it is
removed. A draw by agreement is established in `GAME_EVENTS_V1.md`: a `draw_agreed` event carries **two
Dilithium5 signatures from two different addresses**, and the service asks the referee only whether the
board is still undecided (`board_already_decided`) before writing it. The referee never sees a signature and
must never be asked to trust one, so v2 has no byte for it. `flags` bit 1 is not defined, and a payload that
sets it is refused.

### 2.2 Variant is a claim about the rules, checked twice

The payload's `variant` and the request's JSON `mode` (`classic` / `random` / `anti`) must name the same
ruleset. The **service** compares them and refuses a mismatch before the module runs; the referee judges with
the variant in the payload. Two independent statements that must agree, rather than one trusted.

`variant` is committed by the digest, so a verdict cannot be replayed under another ruleset.

### 2.3 Squares, moves, promotion codes

Squares are v1's: `a1 = 0 … h8 = 63`, file-major.

| `promotion` | meaning | variants |
|---|---|---|
| 0 | not a promotion | all |
| 1 | queen | 0, 1, 2 |
| 2 | rook | 0, 1, 2 |
| 3 | bishop | 0, 1, 2 |
| 4 | knight | 0, 1, 2 |
| 5 | **king** | 2 only |

Code 5 exists because the main Losing Chess variant allows it: a pawn may promote to a king, and the king is
a `mann` — a piece that moves as a king and is worth what any other piece is worth. A payload for Classic or
Random that carries 5 is refused, as an unknown code is in v1.

Castling is encoded as v1 encodes it, and is legal only for `variant` 0 and 1. In an anti game the king's
two-square move matches no legal move and refuses the request.

### 2.4 Size limits

Unchanged from v1 §2.2, with the header one byte longer: payload ≤ 4,096; moves ≤ 1,300; FEN ≤ 92 ASCII
bytes; halfmove `0..=150`; fullmove `1..=10_000`; `day ≤ 3_650_000`. With the longest FEN the payload holds
1,329 moves, so the 1,300 ceiling is still the binding limit.

### 2.5 Who reads this payload, and what each must do about the version

The format is read in four places, and a version byte honoured by only one of them is worse than none:

| Reader | Where | Requirement |
|---|---|---|
| the referee | `adapters/chess-referee/src/referee.rs` | accepts 1 and 2; judges by the payload's `variant` |
| the service, before the referee | `src/games/service.rs` — the identity check, the ply count, the start FEN | reads offsets **by version**, and refuses a `variant` that disagrees with the request's `mode` |
| the web client | `website/src/lib/chess-result.ts` | encodes 2 with a variant when the game is anti |
| the Android client | `ChessResignation.kt` | the same |

The service parses the header itself — version byte, ply count at offset 13 for v1 and 14 for v2, and the
start FEN for Random — so it has to learn the version **before** the referee does. A service still reading v1
offsets against a v2 payload would take `variant` for v1's `DRAW_AGREED` flag and the claimed result for the
ply count, and would do it silently, which is the one failure mode this format cannot afford.

**Where v2 is accepted, and where it is not.** A v2 payload is accepted on the route that names the mode, so
the variant can be checked against it (`POST /api/games/chess/results`). The signed-event route carries no
mode — a resignation or an agreed draw says who declared the game over, not which ruleset it was played under
— so it accepts `result/v1` only, and a v2 payload there is refused rather than trusted. Both kinds of event
keep working, because the payload on that route is optional. Widening it is a separate change that first has
to give that route an answer to "which variant was this game".

## 3. Start positions by variant

| Variant | `FEN_START` | Start |
|---|---|---|
| `0` classic | must be clear | the standard position |
| `1` random | must be set | the FEN; the **service** requires it to equal the start it issued to this wallet for this `day` |
| `2` anti | must be clear | the standard position |

Anti-Chess has no start to issue, so there is no anti FEN. Allowing one would let a client choose a position
the service never bound the game to — the exact hole the issued-start check closed for Random.

## 4. Adjudication — Classic and Random

Identical to v1 §4, including the rule that the first illegal or malformed move refuses the whole request
and that `claimed` is committed but never consulted. Nothing in v1's adjudication changes for these two
variants.

## 5. Adjudication — Anti-Chess

### 5.1 The rules

| # | Rule | Consequence |
|---|---|---|
| B1.1 | the king is not royal; there is no check and no checkmate | a move may leave the mover's own king attacked, and a king may be captured like any other piece |
| B1.2 | no castling | the king's two-square move is illegal; a FEN declaring castling rights is refused |
| B1.3 | a capture, if one exists, must be played | when several captures exist the player chooses; the played move must be one of them |
| B1.4 | a player wins by losing all their pieces | the side with zero pieces has won |
| B1.5 | a player wins by being stalemated | the side to move with no legal move wins |
| B1.6 | a pawn may promote to a king | promotion code 5; a side may therefore hold more than one king |

B1.3 is a rule of the game, not a legality check: the move is legal chess and the request is refused because
the game it describes is not an Anti-Chess game. A refusal is not a verdict (§7).

### 5.2 Two corrections to the first draft of B1

The first draft of this section said "a draw when each side has one piece" and dropped repetition and the
fifty-move rule. Both were wrong, and the first was wrong in a way worth recording, because it is the trap
this whole section exists to avoid.

**Counting pieces cannot decide anything.** In Anti-Chess, king against king is a *win*, not a draw. With
kings two squares apart and the side to move stepping into contact, the opponent must capture — and
capturing the last enemy piece loses the game, because it makes the opponent the player with nothing left.
Material is the one thing an anti endgame is not about.

**Repetition and the fifty-move rule are ordinary draws here**, not optional. Losing chess plays them as
standard chess plays them.

### 5.3 The verdict, in order

Read off the final position. The first rule that matches decides.

| # | Condition | Verdict |
|---|---|---|
| 1 | the player's side has no pieces | **win** |
| 2 | the opponent has no pieces | **loss** |
| 3 | the side to move has no legal move (stalemate) | **win** for that side |
| 4 | the final position has occurred three times | draw |
| 5 | halfmove clock ≥ 100 | draw (fifty-move) |
| 6 | the position is provably dead (§5.4) | draw |
| 7 | none of the above | unfinished |

Rules 1–3 precede the draws for the same reason v1 puts mate and stalemate before the clock: a clock cannot
paper over a finished game, and a draw is never the answer to a stalemate. Rule 3 is the one that inverts:
under the International rules that lichess and the main variant use, the player who cannot move has won.

**Repetition** compares the same 128-bit Zobrist key v1 defines — piece placement, side to move, en passant
target when a capturing pawn is present — and the castling field is always zero here. The key already carries
the side to move, so a repeat counts only when it arrives at the same position with the same player to move,
which is what the rule means.

**The fifty-move rule** is the standard one: 100 plies (fifty moves by each player) without a capture and
without a pawn move. A promotion is a pawn move and resets the counter. This protocol has no claimant, so the
claim is treated as made at the final position, as v1 does.

**There is no fivefold rule and no seventy-five-move rule here.** v1 has both, because it inherited FIDE's
ladder for a game that can be won; in Anti-Chess they would only relabel a draw the fifty-move rule has
already reached. Rules 4 and 5 are the whole ladder: a position that occurs three times, or a clock that
passes 100 plies, is a draw, and nothing waits for a fifth repetition.

**A dead position is a draw only when §5.4 proves it.** An incomplete detection is not a licence to declare a
draw heuristically.

**An agreed draw is the service's**, established through the `draw_agreed` event carrying both players'
signatures. The v2 payload has no flag for it (§2.1).

### 5.4 The dead position, and what this referee refuses to claim

Losing chess draws positions in which neither player can win, as standard chess draws a dead position. That
is the one rule in §5.3 that needs a proof rather than a count, and the only one where a wrong answer is
silent: a draw declared in a won position is unrecoverable.

**The predicate.** The referee calls a position dead exactly when:

> there are exactly two pieces on the board, one bishop on each side, and they stand on squares of opposite
> colour.

That is the shape the rules themselves give as the example — opposite-coloured bishops — and it is the only
shape this referee claims.

**Theorem.** Such a position is dead.

*Proof.* Three claims, each closed before the next.

**(i) No capture is possible, ever.** A bishop never leaves its square colour, and a capture requires the
capturing piece to land on the square the captured piece occupies. The opponent's bishop stands on the other
colour, so it is never on the mover's diagonals. With no other piece on the board, neither bishop can ever
take the other: material is constant and "lose all your pieces" is not a reachable outcome.

**(ii) No stalemate is possible, ever.** A stalemate — which *wins* for the side to move — requires that side
to have no legal move. The opponent does not block it, by (i), and it has no other piece to block itself
with. What remains is the board edge, and that is settled rather than assumed: **every square on the board
has at least one diagonal neighbour on the board** — a corner has exactly one (`a1 → b2`, `a8 → b7`,
`h1 → g2`, `h8 → g7`) and every other square has two to four. That neighbour is empty, because the only
other piece stands on the opposite colour, so a bishop on move always has at least one legal move.

**(iii) The set is closed.** Every legal move is a non-capture, so after it the board still holds exactly two
opposite-coloured bishops: the predicate holds in every position reachable from the final one, not only in
the final one.

From (i)–(iii) neither win is reachable, so the position is dead. ∎

**Checked by enumeration, not only by argument.** `scripts/chess-dead-position-proof.py` walks every
placement of the two bishops on opposite complexes, for each side to move, generating the legal diagonal
moves: 4,096 cases, complete rather than sampled.

| Check | Result |
|---|---|
| cases (placement × side to move) | 4,096 |
| positions with no legal move | **0** |
| placements where a capture is available | **0** |
| closure violations after a legal move | **0** |
| corner-bishop cases | 256 |
| legal moves per position | 7 (1,792), 9 (1,280), 11 (768), 13 (256) |

The minimum is seven moves, not one: even the tightest placement (`h7` against `h8`) has seven. The script
exits non-zero if any of the three claims fails, and the table above is its output — so the claim in this
document can be re-run rather than believed.

**Why the wider reading is refused.** "Every remaining piece is a bishop, on disjoint colour complexes" is a
different claim, and it is not sound. Once a side holds two or more bishops its *own* pieces can block its
diagonals — the opponent's cannot, by (i) — and a self-blocked cluster is a stalemate, which wins. Proving
that no such cage is reachable from a given position is a search, and a position may only be called dead by
exhausting one. So the predicate requires **exactly one bishop each**; a position with more falls to the
draws above.

**What is refused.** Every other dead position. A general answer is a reachability question: along any path
without a capture the material never changes, so the question is whether a capture is reachable at all in a
fixed-material state space, and that space is far larger than this module's fuel allows to exhaust. A bounded
search is worthless here — it can find a capture, and so prove the game alive, long before it can fail to
find one, and a dead position may only be declared by exhausting.

So the rule list is deliberately **sound and incomplete**: the referee declares dead only what it can prove,
and everything else ends by repetition or the fifty-move rule. That is also what the standard ruleset does in
practice — the fifty-move rule is what makes a long anti endgame finish. A future version may add precomputed
tables for small material counts; adding one requires carrying its proof next to it, as this one carries its
own.

Material counting is explicitly **not** a dead-position test here (§5.2).

## 6. Refusal

Refused (outcome `0`) when: the frame is unreadable; the payload is shorter than its header or over a limit;
a field is out of range; `variant` is not `0..=2`; any of `flags` bits 1 through 7 is set; `promotion` is
outside `0..=5`, or is `5` in variant 0 or 1; the FEN is unsupported, illegal, or declares castling rights in
variant 2; a move triple matches no legal move under that variant (castling in anti, a mandatory capture not
taken, an illegal step); or a move leaves the mover's own king in check in variant 0 or 1.

A refusal says nothing about who won. It says this request is not a game this referee can read.

## 7. Output and digest

| Outcome | Code | Classic / Random | Anti |
|---|---|---|---|
| `invalid` | 0 | refused | refused |
| `win` | 1 | the player delivered mate | the player has no pieces, or was stalemated |
| `loss` | 2 | the player was mated | the opponent has no pieces, or was stalemated |
| `tie` | 3 | a draw by a v1 rule | a draw by a rule in §5.3 |
| `cancelled` | 4 | unfinished | unfinished |

`score` is the number of plies replayed, `0` on a refusal.

```text
verdict  sha3_256("UltraChess/result/v2" || input || [outcome] || u32le(score))
refusal  sha3_256("UltraChess/refused/v1" || input)
```

Different domains mean a v1 verdict and a v2 verdict can never be confused, and a refusal still means the
same thing across versions. `input` is the whole ABI frame, so player, frame and payload are all committed.

## 8. What has to change in the board, not just in the payload

The referee in `adapters/chess-referee` is written for one ruleset, and four of its assumptions are the ones
Anti-Chess breaks. They are listed here so the implementation does not start from the belief that a new byte
in the header is enough.

| Assumption today | Where | What Anti-Chess needs |
|---|---|---|
| a FEN is legal only if `kings == [1, 1]`, no pawn on rank one or eight, at most sixteen pieces each | `board.rs` `legal_material` | more than one king per side, after a promotion to king |
| a king is not a promotion; the codes are 1–4 | `board.rs` `promo_kind`, `promo_code` | code 5 in variant 2, refused elsewhere |
| the mover's own king must not be left attacked | `board.rs` `mover_left_in_check` | not asked at all in variant 2: there is no check, so it must not be called |
| castling is generated, validated and its rights revoked | `board.rs` `generate`, `king_legal`, move application | never generated in variant 2; the king's two-square move is illegal |
| "insufficient material" per standard chess | `board.rs` `insufficient_material` | §5.4's bishop rule, in a separate function |

`insufficient_material` must **not** be reused, and it is worth being blunt about why: it is wrong in both
directions for this variant. It calls bare kings dead, and in Anti-Chess king against king is a *win* — the
side forced to capture takes the last enemy piece and loses. It refuses to call opposite-coloured bishops
dead, and in Anti-Chess that is the one position that provably is. Sharing the function would give a right
answer for standard chess and a silently wrong one here, in the same call.

`judge` has no notion of a variant today; the mode has to be carried from the payload into move generation,
legality, the mandatory-capture check and the final read-off. That is the substance of the change.

## 9. Cost

The shape is v1's: linear in `move_count`, with one full legal-move enumeration at the end, plus one extra
pass per ply for the mandatory-capture check. The measured figures must be recorded here from the v2 vectors
before approval; the host's 5,000,000 budget is what decides how long a reportable game may be. A hundred
plies of anti replay have to fit comfortably, because the fifty-move rule is what ends a dead game.

## 10. Vectors Anti-Chess needs before it can be approved

Each vector names the rule it exists to hold down. A vector that passes for the wrong reason is worth
nothing, so each carries its expected verdict and its reason.

Each vector is assigned to exactly one change, so a vector that fails names the change that broke it.

| # | Vector | Change | Expected |
|---|---|---|---|
| 1 | `anti/legal-move` | H1 | a legal Anti move from the standard position is judged, not refused |
| 2 | `anti/capture` | H4 | a legal capture is accepted |
| 3 | `anti/mandatory-capture-refused` | H4 | a legal move that ignores an available capture is refused |
| 4 | `anti/en-passant-is-a-capture` | H4 | en passant satisfies the mandatory capture |
| 5 | `anti/king-promotion` | H2 | code 5 promotes to a king |
| 6 | `anti/two-kings` | H2 | a side holding two kings is judged, not refused |
| 7 | `anti/king-captured` | H3 | a king is taken like any other piece and the game continues |
| 8 | `anti/castling-refused` | H3 | the king's two-square move is refused |
| 9 | `anti/stalemate-is-win` | H5 | the side to move has no legal move and wins |
| 10 | `anti/player-without-pieces` | H5 | the side that lost every piece wins |
| 11 | `anti/threefold` | H6 | draw, same position and same side to move |
| 12 | `anti/fifty-move` | H6 | draw at 100 plies without a capture or pawn move |
| 13 | `anti/promotion-resets-clock` | H6 | a promotion resets the fifty-move counter |
| 14 | `anti/bare-kings-are-not-dead` | H7 | king against king is decisive, not a draw |
| 15 | `anti/dead-opposite-bishops` | H7 | draw, by §5.4 |
| 16 | `v2/classic-and-random-unchanged` | H1 | v1 and v2 give the same outcome for the same game; only the digest domain differs |

Two of these are the ones that catch a plausible-looking mistake rather than a missing feature: 14 refuses to
call a decisive position dead, and 3 refuses to accept a legal move that breaks the compulsory capture.

The service has its own two, and they are the reason a version byte is not enough on its own: a v2 payload
sent to a service that only reads v1 must be **refused with a reason**, never judged under the wrong rules,
and the same payload must be judged once the service reads v2. Those two tests are written as a pair, and
neither may pass in the other's phase.

The module hash changes, so the existing approval (`2222…` v2) is not stretched to cover this: v2 needs its
own vectors executed, its own hash and its own approval.

## 11. What this does not do

- It does not change `result/v1`, the ABI, or any signed verifier field.
- It does not approve anything, and it authorises no payout. Whether an Anti-Chess win is paid, and from
  which pool, is a service policy question, not a referee one.
- It does not carry resignation or a draw agreement. Those stay signed events (`GAME_EVENTS_V1.md`), which
  is why §2.1 removes the flag rather than tightening it.
- It does not implement a general dead-position solver (§5.4), and it does not claim one.
