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

## 9. Cost, measured

Cost is linear in `move_count`, with a full legal-move enumeration at the end and — in Anti-Chess only — one more
enumeration on every non-capturing ply, for the compulsory-capture check. The host's budget is 5,000,000 fuel. The
figures below are from `games::adapters`, which replays every vector through the shipped module twice and compares
the fuel of both runs.

| Request | Fuel | Plies | Fuel per ply |
|---|---|---|---|
| `anti/castling-refused` | 88,170 | 1 | 88,170 |
| `anti/legal-move` | 181,281 | 1 | 181,281 |
| `anti/mandatory-capture-refused` | 216,564 | 3 | 72,188 |
| `anti/capture-taken` | 238,680 | 3 | 79,560 |
| `anti/threefold` | 505,164 | 8 | 63,145 |
| v1 `long-game/one-hundred-and-twenty-plies` | 2,217,897 | 120 | 18,482 |

Anti-Chess costs roughly three to four times what v1 costs per ply, and the **most expensive anti ply measured here
is 181,281 fuel** — in a one-ply game, where the fixed cost of a request dominates.

**An estimate, not a bound.** At about 63,000 fuel per ply the budget covers **roughly 79 plies** of a captureless
anti game. That number comes from the measured average and is not a guarantee for any particular game: the cost of
a ply depends on how many moves the position generates, so a position full of pieces costs more than a shuffled
endgame.

The consequence is worth stating plainly, because it changes what a rule means rather than how fast the module is.
The fifty-move rule needs **100** consecutive plies without a capture or a pawn move; the budget reaches about 79.
A captureless anti game therefore ends in `OutOfFuel` before it ends in a draw — and **`OutOfFuel` is a refusal,
not a draw**. The rule stays in the read-off because it is the correct rule; a game reaches it only when the
positions along the way are cheap enough. This is the same kind of sentence v1 writes about its seventy-five-move
rule: implemented, and unreachable in practice.

Raising the budget, or making the compulsory-capture check cheaper, would move that line. Neither is part of this
version, and the second would not help the case that matters: when **no** capture exists, every move still has to
be examined before the answer is known.

## 10. What is covered, by vectors and by unit tests

A vector is a fixture: an ABI frame replayed through the shipped module and compared byte for byte. A unit test
reaches into a rule directly. The difference matters more here than it does for v1, because **an anti vector can
only begin at the standard position** — `result/v2` forbids a start in an anti payload (§3) — so a scenario that
needs a hand-built position cannot become a vector at all, however important it is.

Three labels, and no fourth. A scenario is **reachable** when a vector exists; the move list inside that vector is
the witness. It is **unit-only** when a named test holds it down. It is **unproven** when neither exists yet — and
*unproven* is the word, not *unreachable*: a witness would settle it, and nobody has searched yet.

### 10.1 Reachable — canonical vectors in `src/games/chess_vectors.rs`

| Vector | Hunk | What it holds down |
|---|---|---|
| `anti/legal-move` | H5 | an anti request is judged, not refused by a gate |
| `anti/capture-taken` | H4 | a capture is a move, and taking it is what the rule asks |
| `anti/mandatory-capture-refused` | H4 | a legal move that ignores an available capture is refused |
| `anti/castling-refused` | H3 | the king's two-square move is not a move here |
| `anti/threefold` | H6 | repetition ends the game, through the real replay |

The full set is 24 vectors: these five plus the 19 canonical v1 vectors, which are unchanged byte for byte.

### 10.2 Unit-only — each naming the test that covers it

| Scenario | Test |
|---|---|
| a pawn promotes to a king, and only in Anti | `a_pawn_promotes_to_a_king_in_anti`, `a_pawn_may_not_promote_to_a_king_in_classic` |
| two kings of one side | `two_kings_of_one_side_coexist_after_a_promotion` |
| five promotion codes, four elsewhere | `anti_generates_five_promotions_and_classic_four` |
| a king may be captured | `a_king_may_be_captured_in_anti`, `capturing_a_king_is_a_capture` |
| exposing the king is legal; there is no check | `a_move_that_leaves_the_king_attacked_is_legal_in_anti`, `an_attacked_king_is_not_in_check_in_anti` |
| castling is never generated and never accepted | `castling_is_never_generated_in_anti`, `a_king_two_square_move_is_refused_in_anti`, `the_anti_start_holds_no_castling_rights` |
| a side that lost everything has won | `an_anti_player_who_lost_every_piece_has_won`, `an_anti_player_whose_opponent_lost_everything_has_lost` |
| stalemate wins for the stalemated side | `a_stalemated_anti_player_has_won_and_a_stalemated_opponent_has_lost` |
| a side with pieces and no move wins, on a witness reached by play | `wins by having pieces and no move, on a witness reached by play` (web port) |
| the fifty-move boundary is exactly 100 plies | `the_fifty_move_boundary_is_exactly_one_hundred` |
| no later draw rule can relabel an earlier one | `the_earlier_draw_rule_answers_and_no_later_one_can_change_it` |
| an empty board outranks the clock | `a_piece_less_player_wins_even_when_the_clock_would_draw` |
| a dead position is a draw | `two_opposite_bishops_are_dead`, `a_dead_position_is_a_draw` |
| the dead predicate refuses to widen | `two_bishops_of_one_colour_are_not_dead`, `bare_kings_are_not_dead`, `one_bishop_and_a_king_are_not_dead`, `a_position_with_three_bishops_is_not_dead` |
| a promotion resets the clock | `a_promotion_resets_the_fifty_move_counter` |
| the repetition key ignores the ruleset | `the_variant_does_not_change_the_position_key`, `the_anti_key_carries_no_castling_rights` |
| v2 offsets, domains and refusals | `a_v2_payload_is_read_at_its_own_offsets`, `the_same_game_under_v1_and_v2_has_one_outcome_and_two_digests`, `a_v2_random_payload_reads_its_start_at_the_shifted_offset`, `an_unknown_version_or_variant_is_refused`, `v2_refuses_every_flag_bit_except_the_start`, `an_anti_v2_payload_may_not_carry_a_start` |
| the v2 verdict digest is pinned | `a_v2_verdict_is_pinned_to_its_bytes` |

Every row names at least one test. A scenario that cannot name one does not belong in this table — it belongs in
10.3, which is the point of having a third label.

### 10.3 Unproven reachability — no witness yet

These are the scenarios people expect to see as anti vectors, and none of them has a known legal sequence from the
standard position. They are **not** called unreachable.

- king against king, reached by play;
- a side holding two kings, reached by play;
- opposite-coloured bishops as the last position of a game;
- an anti game that ends by one side losing its last piece;
- a captureless stretch of 100 plies (§9 says the budget may end the game first).

Finding them is a search, not an opinion. The generator's adjudicator can already play a game, so a witness search
is the natural next step, and every witness found moves a line from this table into 10.1.

One line has already left this table, and not into 10.1: the **side with pieces and no move** was found by a seeded
search over legal anti games on 2026-12-23. It is 77 plies from the standard position, both kings gone — anti permits
capturing them, and that is what makes the position exist — leaving three white pieces and two black pawns on `a4`,
`a5`, `c4`, `c5`, every black pawn blocked head-on with both capture squares empty. Black is to move and has nothing.
It cannot become a vector, because an anti vector must begin at the standard position, so it lives as a named test in
the web port and in §10.2 instead.

**How strong that witness is, stated plainly.** The search that found it ran through the TypeScript port — the same
implementation the test then checks — so this is a **proof by the port**, not an independent confirmation. What the
test does establish is narrow and real: every one of the 77 plies passes the port's own legality gates and no missed
capture, every earlier position is `ongoing`, and the last one is the first terminal position. What it does not
establish is that the Rust referee agrees, because nobody has replayed this move list through it. Doing that means a
Rust test with the same 77 plies, which is a separate hunk — and until it exists, this row is proved by one
implementation, not two.

### 10.4 A green test that proves nothing

`website/src/lib/chess-rules.test.ts` reads the JSON these vectors generate, and the port behind it
(`chess-rules.ts`) is **v1-only**. Three of the five anti vectors fail there, which is honest. The other two —
`anti/mandatory-capture-refused` and `anti/castling-refused` — **pass for the wrong reason**: their expected bytes
are a refusal, and the port refuses a v2 frame it cannot parse under the same `UltraChess/refused/v1` domain. The
bytes match; the port never read the move list.

So a green `chess-rules.test.ts` is **not** evidence that the TypeScript port supports `result/v2`. It becomes
evidence only when the port parses v2, judges the variant, and those two vectors fail for a reason the port can
name — which is Phase 3 work, not this specification.

The service has its own pair of tests, and they are the reason a version byte is not enough on its own: a v2 payload
sent to a service that reads only v1 must be **refused with a reason**, never judged under the wrong rules, and the
same payload must be judged once the service reads v2. Neither may pass in the other's phase.

The module hash changes, so the existing approval (`2222…` v2) is not stretched to cover this: v2 needs its
own vectors executed, its own hash and its own approval.

## 11. What this does not do

- It does not change `result/v1`, the ABI, or any signed verifier field.
- It does not approve anything, and it authorises no payout. Whether an Anti-Chess win is paid, and from
  which pool, is a service policy question, not a referee one.
- It does not carry resignation or a draw agreement. Those stay signed events (`GAME_EVENTS_V1.md`), which
  is why §2.1 removes the flag rather than tightening it.
- It does not implement a general dead-position solver (§5.4), and it does not claim one.
