# Chess clients: one ruleset, one mark language, one authoritative status

Ultra Chess is played on two clients — the website and the Android app — and judged by one service. This note
records the three things that must stay identical between them, so a change on one side cannot quietly fork the
game.

## 1. One ruleset

Both clients replay the same rules, and neither invents a rule of its own:

| concern | website | Android |
| --- | --- | --- |
| rules | `website/src/lib/chess-rules.ts` (a port of the Rust referee) | `ui/chess/ChessRules.kt` |
| opponent | `website/src/lib/chess-ai.ts` | `ui/chess/ChessAi.kt` |
| payload | `website/src/lib/chess-result.ts` | `ui/chess/ChessResignation.kt` (`ChessPayload`) |
| report | `POST /api/games/chess/results` | `POST /api/games/chess/results` (`GamesApi.submitChessResult`) |

`result/v1` (Classic) and `result/v2` (Random, Anti-Chess) are byte-identical across the two clients, and both
test suites pin the same literal bytes rather than trusting each other: `website/src/lib/chess-result.test.ts`
asserts the v1 and v2 layouts, `android-app/.../ChessResignationTest.kt` and `ChessResultBodyTest.kt` assert the
same headers (`010203000000…`, the variant byte at offset 11 of a v2 payload) and the same request body keys
(`address`, `game_id`, `mode`, `result`, `plies`, `payload`, `app`).

## 2. One mark language

A player who learns the board on one client can read it on the other. Each state owns a shape, not a tint of a
neighbouring state:

| state | mark | website | Android |
| --- | --- | --- | --- |
| pieces | Stanuton set, drawn (website) / Unicode glyphs (Android) | `ChessPieces.tsx` | `glyph()` |
| selected | cyan frame plus a wash | `ChessBoard.tsx` | `ChessBoard` composable |
| quiet destination | filled dot | `TargetMark` | destination disc |
| capture | ring around the piece | `TargetMark` | destination ring |
| last move | wash on the two squares | `touched` wash | `lastFrom`/`lastTo` wash |
| check | amber/red frame plus a glow under the king | `checked` mark | `checkedKing` mark |
| forced capture | hatch, dashed frame, struck cross | `HazardMark` | forced-capture ring plus the ruleset note |

Two rules make the board readable at a glance, and both clients follow them:

0. **The pieces are artwork, not a font.** The website draws Colin M.L. Burnett's standard Staunton set
   (`ChessPieces.tsx`, BSD option, attribution in `CHESS-PIECES-NOTICE.md`); a Unicode glyph is a font, so its weight
   and side bearings depend on the device and the same position renders differently everywhere. Android still renders
   glyphs and is the remaining port.
1. **A piece's colour is its side, never its square.** White pieces are bone with a dark edge, black pieces are ink
   with a light edge, on either square tone. The website used to tint the glyph by the square, which drew a white
   piece dark on a light square; that is fixed, and the palette roles (`boardPieceWhite`, `boardPieceBlack` and
   their edges, `--color-piece-white`, `--color-piece-black`) exist for exactly this.
2. **Coordinates live on a rail outside the plate**, not under the pieces, so the same square name is available to a
   screen reader and to a player counting files.

## 3. One authoritative status

A client never decides whether a result was verified. It reports the game and prints what the service said:

- the receipt's `verified` and `reward_units` (`chess-report.ts`, `GamesApi.submitChessResult`);
- the game's standing from `GET /api/games/status`: `pays`, `verified`, `verifier_approved`,
  `verifier_matches_runtime`.

Since the verifier hardening, `verified` is true only when an approved row authorises the module this build runs —
the same predicate a receipt uses. `verifier_approved` alone is not a judgement: a row filed against a catalog
listing id, or naming a superseded referee, sets `verifier_approved` true and `verifier_matches_runtime` false, and
every result stays a claim. That was the state of chess on 2027-01-01; see
`deploy/games-gate2/chess-verifier-reapproval/PROCEDURE.md` for the record that fixes it.

The opponent is a search in the client, never a source of truth: in Classic, Random and Anti-Chess the computer's
moves come out of `legalMoves`, and the finished game is reported to the service like any other. A local engine
cannot make a result verified, and a client that printed its own verdict would be the bug this note exists to
prevent.
